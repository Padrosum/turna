"""Docker'daki geçici Prosody sunucusunda uçtan uca sınama. Yalnız bu makineden erişilir.

python3 server_test.py          testleri çalıştırır, her teste ayrı sunucu açar
python3 server_test.py AD       yalnız adı geçen testi çalıştırır
python3 server_test.py serve    elle deneme için sunucuyu açık tutar (ada, efe, can / test-only)
"""
import os, socket, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

IMAGE = 'turna-prosody-test'
PEER = 'turna-omemo-peer'
CALLER = 'turna-call-peer'
TESTS = ['whole_conversation', 'devices_stay_in_sync', 'wrong_password_ends', 'encrypted_chats', 'foreign_client', 'erases_messages', 'sends_voice', 'sends_files', 'answers_and_marks', 'creates_account', 'keeps_history', 'spare_backup', 'manages_contacts', 'faces_and_blocks', 'manages_groups', 'runs_the_server', 'open_groups', 'calls', 'calls_reach_every_device', 'foreign_call', 'video_calls', 'foreign_video']
run = lambda *a, **k: subprocess.run(a, check=True, **k)
quiet = dict(stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def port():
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        return s.getsockname()[1]


serve = sys.argv[1:] == ['serve']
run('docker', 'build', '-q', '-t', IMAGE, '-', input=b'''FROM debian:trixie-slim
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends prosody lua-unbound >/dev/null
''', stdout=subprocess.DEVNULL)
CARGO = ['cargo', 'test', '-q', '--lib', '--features', 'tls-test']


def session(test=None):
    name = f'turna-test-{os.getpid()}-{test or "serve"}'
    began = time.time()
    with tempfile.TemporaryDirectory() as tmp:
        d = Path(tmp)
        d.chmod(0o755)
        pem, key = d / 'localhost.pem', d / 'localhost.key'
        run('openssl', 'req', '-newkey', 'rsa:2048', '-nodes', '-x509', '-days', '2', '-subj', '/CN=localhost',
            '-addext', 'subjectAltName=DNS:localhost', '-addext', 'basicConstraints=critical,CA:FALSE',
            '-keyout', key, '-out', pem, **quiet)
        key.chmod(0o644)
        xmpp, http = (5222, 5280) if serve else (port(), port())
        (d / 'prosody.cfg.lua').write_text(f'''
    daemonize = false
    log = {{ warn = "*console" }}
    interfaces = {{ "*" }}
    http_interfaces = {{ "*" }}
    http_default_host = "upload.localhost"
    modules_enabled = {{ "roster", "saslauth", "tls", "disco", "ping", "pep", "blocklist", "bookmarks", "offline", "smacks", "carbons", "mam", "presence", "message", "iq", "register_ibr", "admin_adhoc", "admin_shell", "invites", "invites_adhoc", "invites_register", "turna_users" }}
plugin_paths = {{ "/eklenti" }}
admins = {{ "zeynep@localhost" }}
registration_invite_only = false
allow_registration = true
    modules_disabled = {{ "s2s" }}
    smacks_hibernation_time = 1
    c2s_require_encryption = true
    authentication = "internal_hashed"
    certificates = "/etc/prosody/certs"
    VirtualHost "localhost"
      ssl = {{ certificate = "/test/localhost.pem", key = "/test/localhost.key" }}
      disco_items = {{ {{ "rooms.localhost" }}, {{ "upload.localhost" }} }}
    Component "rooms.localhost" "muc"
      modules_enabled = {{ "muc_mam" }}
    Component "upload.localhost" "http_file_share"
      http_external_url = "http://{'10.0.2.2' if serve else '127.0.0.1'}:{http}/"
      http_file_share_access = {{ "localhost" }}
    ''')
        start = ' && '.join([f'prosodyctl --config /test/prosody.cfg.lua register {u} localhost test-only'
                             for u in ('ada', 'efe', 'can', 'defne', 'bot', 'zeynep')] + ['exec prosody --config /test/prosody.cfg.lua'])
        run('docker', 'run', '-d', '--name', name, '--user', 'prosody', '-v', f'{d}:/test:ro',
            '-v', f'{Path(__file__).resolve().parent}/server:/eklenti:ro',
            '-p', f'127.0.0.1:{xmpp}:5222', '-p', f'127.0.0.1:{http}:5280', IMAGE, 'sh', '-c', start,
            stdout=subprocess.DEVNULL)
        try:
            for _ in range(100):
                try:
                    with socket.create_connection(('127.0.0.1', xmpp), 1) as s:
                        s.settimeout(1)
                        s.sendall(b"<stream:stream to='localhost' xmlns='jabber:client' "
                                  b"xmlns:stream='http://etherx.jabber.org/streams' version='1.0'>")
                        if s.recv(64):
                            break
                except OSError:
                    pass
                time.sleep(.2)
            else:
                raise SystemExit('Prosody açılmadı')
            if serve:
                print(f'127.0.0.1:{xmpp} hazır. Sertifika: {pem}', flush=True)
                while True:
                    time.sleep(60)
            env = dict(os.environ, SSL_CERT_FILE=str(pem), TURNA_TEST_ENDPOINT=f'127.0.0.1:{xmpp}',
                       TURNA_TEST_CONTAINER=name)
            peers = {'foreign_client': ('omemo_peer.py', PEER), 'foreign_call': ('call_peer.py', CALLER), 'foreign_video': ('call_peer.py', CALLER)}
            if test in peers:
                script, image = peers[test]
                run('docker', 'run', '-d', '--name', f'{name}-bot', '--network', f'container:{name}', '-v', f'{d}:/test:ro',
                    '-v', f'{Path(__file__).resolve().parent}/tests/{script}:/peer.py:ro', image, stdout=subprocess.DEVNULL)
            log = subprocess.run([*CARGO, f'net::server_test::{test}', '--', '--exact', '--nocapture'], env=env,
                                 text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            passed = log.returncode == 0 and '1 passed' in log.stdout
            print(f'{"GEÇTİ" if passed else "KALDI"} {test} ({time.time() - began:.0f} sn)', flush=True)
            if not passed:
                print(log.stdout[-5000:])
                for box in (name, f'{name}-bot'):
                    subprocess.run(['docker', 'logs', '--tail', '40', box])
            return passed
        finally:
            subprocess.run(['docker', 'rm', '-f', f'{name}-bot', name], **quiet)


if serve:
    session()
else:
    chosen = [t for t in TESTS if not sys.argv[1:] or t in sys.argv[1:]]
    if 'foreign_client' in chosen:
        run('docker', 'build', '-q', '-t', PEER, '-', input=b'''FROM python:3.13-slim
RUN pip install -q --root-user-action=ignore slixmpp-omemo==2.2.0
CMD ["python", "-I", "/peer.py"]
''', stdout=subprocess.DEVNULL)
    if {'foreign_call', 'foreign_video'} & set(chosen):
        run('docker', 'build', '-q', '-t', CALLER, '-', input=b'''FROM python:3.13-slim
RUN pip install -q --root-user-action=ignore slixmpp==1.10.0 aiortc==1.14.0 numpy
CMD ["python", "-I", "/peer.py"]
''', stdout=subprocess.DEVNULL)
    run(*CARGO, '--no-run')
    with ThreadPoolExecutor(len(chosen)) as pool:
        sys.exit(not all(list(pool.map(session, chosen))))
