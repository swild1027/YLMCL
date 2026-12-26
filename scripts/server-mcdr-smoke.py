"""Windows integration. Use an isolated Python environment with MCDReforged.

The real bridge controls only a disposable, offline Java console fixture.
No existing MCDR directory, game or permission configuration is accepted.
"""
import importlib.metadata
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import uuid


JAVA = r'''
import java.io.*;
import java.nio.file.*;
class Witness {
    public static void main(String[] ignored) throws Exception {
        Path world=Path.of("world");
        Files.createDirectories(world);
        try(var file=new RandomAccessFile(world.resolve("session.lock").toFile(),"rw");
            var lock=file.getChannel().lock()) {
            Files.writeString(world.resolve("level.dat"), "synthetic world");
            System.out.println("[12:00:00] [Server thread/INFO]: Starting minecraft server version 1.20.1");
            System.out.println("[12:00:00] [Server thread/INFO]: Starting Minecraft server on 127.0.0.1:25562");
            System.out.println("[12:00:00] [Server thread/INFO]: Done (0.123s)! For help, type \"help\"");
            var in=new BufferedReader(new InputStreamReader(System.in));
            String line;
            while ((line=in.readLine()) != null) {
                if ("stop".equals(line)) break;
                Files.writeString(Path.of("received.txt"),line+"\n",StandardOpenOption.CREATE,StandardOpenOption.APPEND);
                System.out.println("[12:00:01] [Server thread/INFO]: received "+line);
            }
            Files.writeString(world.resolve("saved.txt"), "clean stop");
        }
    }
}
'''


def exercise(binary, jdk, base):
    from importlib.resources import files
    from ruamel.yaml import YAML
    flags = subprocess.CREATE_NO_WINDOW
    outer = base / '控制台'
    root = outer / '游戏 正式服'
    plugins = outer / 'plugins'
    manager = base / 'manager'
    manager.mkdir()
    root.mkdir(parents=True)
    plugins.mkdir()
    bridge = plugins / 'ylmcl_bridge.py'
    resources = files('mcdreforged').joinpath('resources')
    permissions = resources.joinpath('default_permission.yml').read_bytes()
    (outer / 'permission.yml').write_bytes(permissions)
    (outer / 'start.bat').write_text('echo wrong>never-run.txt\n', encoding='ascii')
    (root / 'server.properties').write_text('motd=witness\n', encoding='ascii')
    (root / 'Witness.java').write_text(JAVA, encoding='ascii')
    subprocess.run([jdk / 'bin/javac.exe', 'Witness.java'], cwd=root, check=True, creationflags=flags)
    config = dict(working_directory=root.name, start_command=[str(jdk / 'bin/java.exe'), '-cp', '.', 'Witness'],
                  plugin_directories=['plugins'], handler='vanilla_handler', check_update=False,
                  telemetry=False, advanced_console=False, handler_detection=False,
                  disable_console_thread=False, disable_console_color=True, language='en_us')
    cfg = outer / 'config.yml'
    # MCDR itself fills omitted settings on first load. Supply a complete
    # configuration so we can check byte preservation across both modes.
    complete = YAML(typ='safe').load(resources.joinpath('default_config.yml').read_text(encoding='utf-8'))
    complete.update(config)
    original = json.dumps(complete, ensure_ascii=False).encode()
    cfg.write_bytes(original)
    server_id = None

    def rpc(op, **args):
        req = json.dumps(dict(protocol=1, op=op, id=server_id, **args)).encode()
        call = subprocess.run([binary, 'request', manager], input=req, capture_output=True,
                              creationflags=flags, timeout=12)
        assert call.returncode == 0, (op, call.stderr.decode(errors='replace')[:250])
        result = json.loads(call.stdout)
        if 'error' in result:
            raise RuntimeError(result['error'])
        return result['value']

    def rejected(op, **args):
        try:
            rpc(op, **args)
        except RuntimeError:
            return
        raise AssertionError('unexpected approval for ' + op)

    def confirm(**args):
        return dict(requestId=uuid.uuid4().hex, confirmed=True, **args)

    def wait_for(test, seconds=18):
        until = time.monotonic() + seconds
        while True:
            snapshot = rpc('status', logCursor=None)
            if test(snapshot):
                return snapshot
            if time.monotonic() >= until:
                raise TimeoutError((snapshot.get('state'), snapshot.get('mcdr')))
            time.sleep(.16)

    def ready(state):
        return wait_for(lambda s: s['state'] == state and s['mcdr']['connected'])

    def play(external_start=False):
        previous = 'different-generation'
        if not external_start:
            previous = ready('stopped')['generation']
            review = rpc('mcdrReview')
            start = confirm(proof=review['proof'], generation=previous)
            assert rpc('mcdrStart', **start)['accepted']
            assert rpc('mcdrStart', **start)['accepted']
        run = ready('running')
        assert run['localPort']==25562
        assert rpc('diagnose')['status']['generation']==run['generation']
        assert run['generation'] != previous
        rejected('command', line='stale', generation=previous)
        rejected('command', line='first\nsecond', generation=run['generation'])
        rejected('backup', **confirm())
        assert rpc('command', line='say hello', generation=run['generation'])['accepted']
        wait_for(lambda v: any('received say hello' in l for l in v.get('logTail', {}).get('lines', [])))
        assert (root / 'received.txt').read_text().splitlines()[-1] == 'say hello'
        assert rpc('command', line='!!MCDR plugin list', generation=run['generation'])['accepted']
        wait_for(lambda v: any('ylmcl' in l.lower() for l in v.get('logTail', {}).get('lines', [])))
        rejected('stop', **confirm(generation=previous))
        assert rpc('stop', **confirm(generation=run['generation']))['accepted']
        ready('stopped')
        assert (root / 'world/saved.txt').read_text() == 'clean stop'
        snap = rpc('backup', **confirm())
        assert rpc('verifyBackup', backupId=snap['id'])['issueCount'] == 0
        print('PASS Java readiness, scoped commands, lifecycle, stopped backup', flush=True)

    host = subprocess.Popen([binary, 'serve', manager], creationflags=flags)
    external = None
    try:
        time.sleep(.45)
        assert host.poll() is None
        assert rpc('inspect', root=str(outer))['mcdrChild'] == root.name
        rejected('register', root=str(outer))
        server_id = rpc('register', root=str(root))['id']
        details = rpc('details')
        combined = rpc('details', includeOverview=True)
        assert combined.pop('overview') and combined == details and details['mcdrParent']
        review = rpc('mcdrReview')
        assert not review['paired'] and not review['conflict']
        rejected('mcdrPair', proof=review['proof'], requestId=uuid.uuid4().hex)
        cfg.write_bytes(original + b'\n')
        rejected('mcdrPair', **confirm(proof=review['proof']))
        cfg.write_text(json.dumps(dict(complete, start_command='start.bat'),ensure_ascii=False),encoding='utf-8')
        assert rpc('mcdrReview')['missingScript']
        inner=root/'start.bat'
        inner.write_text('echo one')
        prior = rpc('mcdrReview')
        assert not prior['missingScript']
        inner.write_text('echo two')
        rejected('mcdrPair', **confirm(proof=prior['proof']))
        inner.unlink()
        cfg.write_bytes(original)
        bridge.write_text('# operator-owned\n')
        rejected('mcdrPair', **confirm(proof=review['proof']))
        assert bridge.read_text() == '# operator-owned\n'
        bridge.unlink()
        # The external MCDR and its JVM are already live before pairing.
        # Load only the newly reviewed plugin, with no global reload.
        with (base/'external.log').open('wb') as out:
            external = subprocess.Popen([sys.executable, '-I', '-X', 'utf8', '-m', 'mcdreforged','start'],
                                        cwd=outer, stdout=out, stdin=subprocess.PIPE, stderr=out, creationflags=flags)
        for _ in range(100):
            if b'Done (' in (base/'external.log').read_bytes():
                break
            time.sleep(.1)
        assert (root/'world/level.dat').is_file() and external.poll() is None
        assert rpc('mcdrPair', **confirm(proof=review['proof']))['paired']
        assert bridge.is_file()
        assert cfg.read_bytes() == original
        assert rpc('status')['state'] == 'disconnected'
        rejected('start', java='never', jar='never', **confirm())
        fake = subprocess.run([binary, 'request', manager],
            input=json.dumps(dict(protocol=1,op='mcdrAttach',id=server_id,token='bad',pid=os.getpid())).encode(),
            creationflags=flags, capture_output=True, timeout=10)
        assert fake.returncode or 'error' in json.loads(fake.stdout)
        assert rpc('status')['state']=='disconnected'
        print('PASS explicit pairing, collision, stale preview and wrong peer', flush=True)
        # No shell, network, auto update, game downloads or real operator data.
        external.stdin.write(b'!!MCDR plugin load ylmcl_bridge.py\n')
        external.stdin.flush()
        linked = ready('running')
        assert not linked['mcdr']['owned']
        rejected('mcdrExit', **confirm(generation=linked['generation']))
        play(external_start=True)
        rejected('mcdrExit', **confirm(generation=ready('stopped')['generation']))
        assert external.poll() is None
        external.terminate()
        external.wait(timeout=8)
        wait_for(lambda s: s['state'] == 'disconnected')
        rejected('command', line='stale')
        rejected('mcdrLaunch', **confirm(python=sys.executable, proof=review['proof']))
        review = rpc('mcdrReview', python=sys.executable)
        opened = rpc('mcdrLaunch', **confirm(python=sys.executable, proof=review['proof']))
        assert opened['environmentStarted']
        assert ready('stopped')['mcdr']['owned']
        rejected('retireManager')
        rejected('mcdrLaunch', **confirm(python=sys.executable, proof=review['proof']))
        rejected('mcdrUnpair', **confirm())
        play()
        stopped = ready('stopped')
        assert rpc('mcdrExit', **confirm(generation=stopped['generation']))['accepted']
        wait_for(lambda s: not s['mcdr']['owned'] and not s['mcdr']['connected'])
        old = rpc('mcdrReview')['pairing']
        assert rpc('mcdrUnpair', **confirm(pairing=old))['removed']
        assert not bridge.exists() and not (outer/'never-run.txt').exists()
        assert cfg.read_bytes() == original
        assert (outer / 'permission.yml').read_bytes() == permissions
        assert rpc('mcdrPair', **confirm(proof=rpc('mcdrReview')['proof']))['paired']
        rejected('mcdrUnpair', **confirm(pairing=old))
        edited=bridge.read_bytes()+b'\n# user edit\n'
        bridge.write_bytes(edited)
        assert rpc('mcdrReview')['conflict']
        assert not rpc('mcdrUnpair', **confirm(pairing=rpc('mcdrReview')['pairing']))['removed']
        assert bridge.read_bytes()==edited
        assert (root/'received.txt').read_text().splitlines() == ['say hello', 'say hello']
        print('PASS owned MCDR environment, duplicate launch refusal, clean shutdown, revocation', flush=True)
    except BaseException:
        for p in [base/'external.log', outer/'logs/MCDR.log']:
            if p.is_file():
                print(p.read_text(encoding='utf-8',errors='replace')[-1050:])
        raise
    finally:
        if external and external.poll() is None:
            external.terminate()
            external.wait(timeout=8)
        if host.poll() is None:
            try:
                rpc('retireManager')
                host.wait(timeout=5)
            except Exception:
                host.terminate()
                host.wait(timeout=8)
        time.sleep(.5)


if __name__ == '__main__':
    assert os.name == 'nt' and sys.flags.optimize == 0
    print('MCDReforged', importlib.metadata.version('mcdreforged'))
    binary, jdk, parent = (Path(p).resolve(strict=True) for p in sys.argv[1:])
    with tempfile.TemporaryDirectory(dir=parent, prefix='ylmcl-mcdr-') as work:
        exercise(binary, jdk, Path(work))
