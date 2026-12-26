"""Local interface for the paired Windows YLMCL server suite.

No listener, web service or game-side agent. The installer appends a
Windows-user protected pairing ticket to this file. Never log the ticket,
MCDR configuration, control requests or console input.
"""
from collections import deque
import ctypes as ct
from ctypes import wintypes as wt
import hashlib
import json
import os
import secrets
import threading

PLUGIN_METADATA = {
    'id': 'ylmcl_bridge',
    'version': '1.0.0',
    'name': 'YLMCL',
    'description': '将本机 MCDR 的服务器状态与控制台连接到已配对的 YLMCL。',
    'author': 'YLMCL',
    'dependencies': {'mcdreforged': '>=2.16.0'},
}

_stop = threading.Event()
_mutex = threading.Lock()
_thread = None
_lines = deque(maxlen=160)
_offset = 0
_generation = secrets.token_hex(16)
_pid = None
_stopping = False
_launch = os.environ.pop('YLMCL_MCDR_LAUNCH', None)


class _Blob(ct.Structure):
    _fields_ = [('size', wt.DWORD), ('data', ct.c_void_p)]


def _unseal():
    encrypted = ct.create_string_buffer(bytes.fromhex(_PAIRING))
    src = _Blob(len(encrypted) - 1, ct.addressof(encrypted))
    out = _Blob()
    decrypt = ct.windll.crypt32.CryptUnprotectData
    if not decrypt(ct.byref(src), None, None, None, None, 1, ct.byref(out)):
        raise OSError('unpaired')
    try:
        return json.loads(ct.string_at(out.data, out.size))
    finally:
        ct.memset(out.data, 0, out.size)
        ct.windll.kernel32.LocalFree(ct.c_void_p(out.data))


def _connect(ticket):
    import msvcrt
    kernel = ct.WinDLL('kernel32', use_last_error=True)
    create = kernel.CreateFileW
    create.restype = wt.HANDLE
    # SQOS identification only. Never let a pipe server impersonate MCDR.
    handle = create(ct.c_wchar_p(ticket['pipe']), 0xc0000000, 0, None, 3, 0x110000, None)
    if handle in (None, ct.c_void_p(-1).value):
        return None
    try:
        pid = wt.DWORD()
        if not kernel.GetNamedPipeServerProcessId(wt.HANDLE(handle), ct.byref(pid)):
            return None
        kernel.OpenProcess.restype = wt.HANDLE
        process = kernel.OpenProcess(0x1000, False, pid)
        if not process:
            return None
        try:
            name = ct.create_unicode_buffer(32768)
            size = wt.DWORD(len(name))
            if not kernel.QueryFullProcessImageNameW(wt.HANDLE(process), 0, name, ct.byref(size)):
                return None
            if not _same_path(name.value, ticket['suite']):
                return None
            digest = hashlib.sha256()
            with open(name.value, 'rb') as image:
                for block in iter(lambda: image.read(262144), b''):
                    digest.update(block)
            if digest.hexdigest() != ticket['image']:
                return None
        finally:
            kernel.CloseHandle(wt.HANDLE(process))
        fd = msvcrt.open_osfhandle(handle, os.O_BINARY | os.O_RDWR | os.O_NOINHERIT)
        handle = None
        return os.fdopen(fd, 'r+b', buffering=0)
    finally:
        if handle is not None:
            kernel.CloseHandle(wt.HANDLE(handle))


def _same_path(a, b):
    def absolute(p):
        return os.path.normcase(os.path.realpath(p).removeprefix('\\\\?\\'))
    return absolute(a) == absolute(b)


def _config(server, ticket):
    current = server.get_mcdr_config()
    if not _same_path(os.getcwd(), ticket['outer']) or not _same_path(
            current['working_directory'], ticket['root']):
        raise ValueError('changed working directory')
    return current


def _append(text):
    global _offset
    if _stop.is_set():
        return
    line = str(text)[:1024]
    with _mutex:
        _lines.append(line)
        _offset += 1


def on_info(server, info):
    if info.is_from_server:
        _append(info.raw_content)


def _console_command(server, line):
    # Keep console permission checks and the original MCDR reply. Only
    # this command source is observed; unrelated MCDR logs stay private.
    source = server.get_console_command_source()
    original = source.reply

    def reply(message, **kwargs):
        original(message, **kwargs)
        text = kwargs.get('console_text') or message
        _append(text.to_plain_text() if hasattr(text, 'to_plain_text') else text)

    source.reply = reply
    server.execute_command(line, source=source)


def _observe(server, cursor, tail):
    global _generation, _pid, _stopping, _offset
    pid = server.get_server_pid()
    alive = server.is_server_running()
    ready = server.is_server_startup()
    info = server.get_server_information() if alive and ready else None
    with _mutex:
        if pid != _pid:
            _pid = pid
            _generation = secrets.token_hex(16)
            _stopping = False
            if pid is not None:
                _lines.clear()
                _offset = 0
        state = ('stopped' if not alive and pid is None else 'stopping' if _stopping
                 else 'running' if alive and ready else 'starting')
        reply = {'state': state, 'generation': _generation, 'pid': pid}
        if state == 'running' and info:
            reply['port'] = info.port
            reply['version'] = info.version
        if tail:
            first = _offset - len(_lines)
            start = cursor.get('offset', -1) if isinstance(cursor, dict) else -1
            reset = not (isinstance(start, int) and first <= start <= _offset
                         and cursor.get('generation') == _generation)
            reply['logTail'] = {
                'cursor': {'generation': _generation, 'offset': _offset},
                'reset': reset, 'lines': list(_lines)[0 if reset else start - first:],
            }
        return reply


def on_server_start(server):
    _observe(server, None, False)


def _dispatch(server, ticket, req):
    global _stopping
    op = req['op']
    if op == 'revoke':
        _stop.set()
        return {'accepted': True}
    config = _config(server, ticket)
    current = _observe(server, req.get('cursor'), 'cursor' in req)
    if op == 'observe':
        return current
    if req.get('generation') != current['generation'] or _stop.is_set():
        return {'error': 'changed'}
    if op == 'start' and current['state'] == 'stopped':
        command = json.dumps(config['start_command'], ensure_ascii=False, separators=(',', ':'))
        if hashlib.sha256(command.encode()).hexdigest() != req.get('commandHash'):
            return {'error': 'config'}
        if server.start():
            return {'accepted': True}
    elif op == 'stop' and current['state'] in ('running', 'starting'):
        if server.stop():
            with _mutex:
                _stopping = True
            return {'accepted': True}
    elif op == 'exit' and current['state'] == 'stopped':
        if server.exit():
            return {'accepted': True}
    elif op == 'command' and current['state'] == 'running':
        line = req['line']
        if isinstance(line, str) and line.strip() and len(line.encode()) <= 4096 and not any(
                c in line for c in '\n\r\0'):
            if line.startswith('!!'):
                _console_command(server, line)
            else:
                server.execute(line)
            return {'accepted': True}
    return {'error': 'not-accepted'}


def _send(pipe, data):
    raw = (json.dumps(data, ensure_ascii=False, separators=(',', ':')) + '\n').encode()
    if len(raw) > 1024 * 1024 or pipe.write(raw) != len(raw):
        raise OSError('incomplete frame')


def _serve(server, ticket, pipe):
    _send(pipe, {'op': 'mcdrAttach', 'protocol': 1, 'id': ticket['id'],
                 'token': ticket['token'], 'pid': os.getpid(), 'launch': _launch})
    pending = bytearray()
    while not _stop.is_set():
        block = pipe.read(16384)
        if not block or _stop.is_set():
            return
        pending.extend(block)
        if len(pending) > 32768:
            return
        if pending.endswith(b'\n'):
            req = json.loads(pending)
            pending.clear()
            try:
                reply = _dispatch(server, ticket, req)
            except Exception:
                reply = {'error': 'failed'}
            _send(pipe, reply)


def _worker(server, ticket):
    delay = 0.2
    while not _stop.is_set():
        try:
            if not os.path.isfile(ticket['plugin']):
                _stop.set()
                return
            _config(server, ticket)
            pipe = _connect(ticket)
            if pipe:
                with pipe:
                    _serve(server, ticket, pipe)
        except (OSError, ValueError, KeyError, TypeError):
            pass
        _stop.wait(delay)
        delay = min(4, delay * 2)


def on_load(server, old_module):
    global _thread
    if os.name != 'nt':
        return
    try:
        ticket = _unseal()
        _config(server, ticket)
    except Exception:
        server.logger.warning('YLMCL 配对与当前用户或目录不符，请重新连接。')
        return
    _observe(server, None, False)
    _thread = threading.Thread(target=_worker, args=(server, ticket), daemon=True, name='YLMCL')
    _thread.start()


def on_unload(server):
    _stop.set()
    if _thread and _thread.is_alive():
        kernel = ct.WinDLL('kernel32')
        kernel.OpenThread.restype = wt.HANDLE
        handle = kernel.OpenThread(1, False, _thread.native_id)
        if handle:
            try:
                kernel.CancelSynchronousIo(wt.HANDLE(handle))
            finally:
                kernel.CloseHandle(wt.HANDLE(handle))
        _thread.join(timeout=1)


# The installer appends _PAIRING below. It only works for this Windows user.
