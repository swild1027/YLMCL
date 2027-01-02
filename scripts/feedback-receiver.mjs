// Optional self-hosted receiver. Bind locally behind a TLS reverse proxy.
// Run with Node 24+ and a writable database path outside the site directory.
import { createServer } from 'node:http';
import { DatabaseSync } from 'node:sqlite';
import { isAbsolute } from 'node:path';
import { pathToFileURL } from 'node:url';

export function receiver(file) {
  const db = new DatabaseSync(file);
  db.exec("PRAGMA busy_timeout=3000");
  db.exec("CREATE TABLE IF NOT EXISTS incidents(slot INTEGER NOT NULL,kind INTEGER NOT NULL,code INTEGER NOT NULL,reason INTEGER NOT NULL,host INTEGER NOT NULL,amount INTEGER NOT NULL,PRIMARY KEY(slot,kind,code,reason,host))");
  const trim = db.prepare("DELETE FROM incidents WHERE slot <= ?");
  const add = db.prepare("INSERT OR IGNORE INTO incidents SELECT ?,?,?,?,?,? WHERE (SELECT COUNT(*) FROM incidents WHERE slot=?)<100");
  const seen = db.prepare("SELECT 1 FROM incidents WHERE slot=? AND kind=? AND code=? AND reason=? AND host=?");
  const summary = db.prepare("SELECT kind,code,reason,host,COUNT(*) AS windows,MAX(amount) AS amount,MAX(slot) AS last FROM incidents WHERE slot>? GROUP BY kind,code,reason,host ORDER BY windows DESC,last DESC,kind,code,reason,host LIMIT 40");
  const server = createServer({requestTimeout:10000,headersTimeout:8000,maxHeaderSize:8192},async(req,res)=>{
    function reply(code, result={ok:false}) {
      res.writeHead(code,{'content-type':'application/json','cache-control':'no-store','connection':'close'});
      res.end(JSON.stringify(result));
    }
    try {
      const slot=Math.floor(Date.now()/900000);
      if(req.method==='GET' && req.url==='/summary'){
        trim.run(slot-672);
        return reply(200,{version:'1.0.1',rows:summary.all(slot-672)});
      }
      if(req.method!=='POST'||req.url!=='/v1') return reply(404);
      if(req.headers['content-type']!=='application/json'||!/^\d{1,2}$/.test(req.headers['content-length']||'')) return reply(400);
      let raw='';
      for await(const part of req){raw+=part;if(raw.length>99)return reply(413);}
      let row;
      try {row=JSON.parse(raw);} catch {return reply(400);}
      if(!Array.isArray(row)||row.length!==5||row.some((v,i)=>!Number.isInteger(v)||v<0||v>[8,19,16,7,64][i])||row[1]===0) return reply(422);
      if(row[1]===19)return reply(200,{ok:true,probe:true});
      trim.run(slot-672);
      add.run(slot,...row,slot);
      if(!seen.get(slot,...row.slice(0,4)))return reply(429);
      reply(200,{ok:true});
    } catch { if(!res.headersSent)reply(503); }
  });
  server.on('close',()=>db.close());
  return server;
}
if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href){
  if(!process.argv[2]||!isAbsolute(process.argv[2]))throw Error('Pass an absolute database path');
  receiver(process.argv[2]).listen(Number(process.env.PORT||8787),'127.0.0.1');
}
