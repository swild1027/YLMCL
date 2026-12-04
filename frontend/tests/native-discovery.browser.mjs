import assert from "node:assert/strict";
import { chromium } from "playwright";

const browser = await chromium.launch({executablePath:process.env.BROWSER_EXECUTABLE});
try {
  const page = await browser.newPage({viewport:{width:1180,height:830}});
  page.on("console",msg=>{if(msg.type()==="error") console.log(msg.text());});
  page.on("pageerror",e=>console.log(e.stack));
  await page.addInitScript(() => {
    const good = "C:/Players/MyGames";
    const noisy = "D:/Work/TestCopies";
    const found = "D:/Backup/Found";
    let exclusions = [], added = false, deep = false;
    window.discoveryCalls = [];
    const instance = (id,root) => ({
      id, name:"联机生存", schema_version:1, game_dir:root,
      source:{kind:"local",id:"local-version"},
      components:[{id:"game",version:"1.20.1"}],
      identity:{name:"Steve",uuid:"test"},
      install_revision:0,installed:true,selected:id==="good",
    });
    const data = [
      {record:instance("good",good), issues:[]},
      {record:instance("sample",noisy), issues:[{code:"missing_client_jar",message:"fixture JAR was never copied"}]},
      {record:instance("candidate",found), issues:[]},
    ];
    const registered=()=>data.slice(0,added?3:2).filter(d=>!exclusions.some(root=>d.record.game_dir.startsWith(root)));
    function pool(d) {
      const r=d.record;
      return {pool:{pool_id:r.id,kind:"discovered",root:r.game_dir,name:r.id,version_count:1},
        versions:[{version_id:"1.20.1",instance_id:r.id,display_name:r.name,version_dir:r.game_dir+"/versions/1.20.1",
          cover:{kind:"vanilla"},minecraft_version:"1.20.1",category:"vanilla",supported:true,json_valid:true,client_jar_present:d.issues.length===0,issues:d.issues}]};
    }
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener:()=>{}};
    window.__TAURI_INTERNALS__ = {
      transformCallback:()=>1,
      invoke:async (command,args) => {
        window.discoveryCalls.push({command,args});
        switch(command){
          case "launcher_state": return { settings:{} };
          case "list_accounts": return { accounts:[] };
          case "list_instances": return {instances:registered().map(d=>d.record),issues:[],selected_instance_id:"good"};
          case "active_downloads": return { tasks:[] };
          case "suite_info": return { installed:false };
          case "get_appearance": return {target:args.target,display_name:"Steve",model:"classic",source:"default"};
          case "version_scan_bootstrap": return {should_auto_scan:false};
          case "get_version_cover": return {kind:"vanilla"};
          case "list_version_pools": return {pools:registered().map(pool),excluded_roots:exclusions};
          case "start_version_scan": deep=args.request.include_fixed_volumes;return {scan_id:"deep"};
          case "version_scan_status": return {scan_id:"deep",state:"completed",scope:deep?"fixed_volumes":"known_roots",started_unix_ms:0,directories_visited:10,pools:[],candidates:[found]};
          case "set_version_discovery_exclusions": exclusions=args.roots;return;
          case "add_version_root": if(args.request.path!==found)throw Error("unexpected root");added=true;return pool(data[2]);
          default: return null;
        }
      },
    };
  });
  await page.goto(process.env.FRONTEND_URL+"/#instances");
  await page.getByText("缺少客户端 JAR",{exact:true}).waitFor();
  assert.equal(await page.locator(".version-row").count(),2);
  assert.equal(await page.locator(".version-row-location").count(),2);
  const sample=page.locator(".version-row").filter({hasText:"缺少客户端 JAR"});
  assert.equal(await sample.getByRole("button",{name:"启动",exact:true}).count(),0);
  await page.getByText("查找本机版本",{exact:true}).click();
  await page.getByRole("button",{name:"深度扫描",exact:true}).click();
  await page.getByText("待确认的目录 · 1 个").click();
  await page.getByText("D:/Backup/Found",{exact:true}).waitFor();
  assert.equal(await page.locator(".version-row").count(),2);
  assert.equal(await page.evaluate(()=>window.discoveryCalls.some(c=>c.command==="add_version_root")),false);
  await page.getByRole("button",{name:"加入版本库",exact:true}).click();
  await page.getByText("当前版本池").waitFor();
  const picker=page.getByRole("button",{name:/版本池：candidate/});
  await picker.click();
  await page.getByRole("button",{name:/全部实例/}).click();
  assert.equal(await page.locator(".version-row").count(),3);
  const manage=page.getByRole("button",{name:"管理扫描排除目录",exact:true});
  if (!await manage.isVisible()) await page.getByText("查找本机版本",{exact:true}).click();
  await manage.click();
  const modal=page.getByRole("dialog",{name:"管理扫描排除目录"});
  await modal.locator("textarea").fill("D:/Work/TestCopies");
  await modal.getByRole("button",{name:"保存排除目录",exact:true}).click();
  await sample.waitFor({state:"detached"});
  await page.waitForFunction(()=>document.querySelectorAll(".version-row").length===2, undefined, {timeout:5000}).catch(async error=>{console.log(await page.locator("body").innerText(), await page.evaluate(()=>window.discoveryCalls.slice(-12)));throw error;});
  const changes=await page.evaluate(()=>window.discoveryCalls.filter(c=>c.command==="set_version_discovery_exclusions").map(c=>c.args.roots));
  assert.deepEqual(changes,[["D:/Work/TestCopies"]]);
  console.log("PASS version discovery: names keep distinct roots, broken row has no launch, explicit candidate admission, exclusion refresh");
} finally {
  await browser.close();
}
