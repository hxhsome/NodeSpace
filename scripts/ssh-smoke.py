import getpass
import os
from pathlib import Path
import shlex
import shutil
import socket
import subprocess
import tempfile
import time


def main():
    root = Path(__file__).resolve().parents[1]
    sshd = shutil.which("sshd") or "/usr/sbin/sshd"
    if not Path(sshd).is_file():
        raise SystemExit("This isolated smoke test requires a local OpenSSH server.")
    subprocess.run(["cargo", "build", "--no-default-features", "--example", "ssh_smoke"], cwd=root / "src-tauri", check=True)
    with tempfile.TemporaryDirectory(prefix="nodescope 研发 & (!)-") as temporary:
        directory = Path(temporary)
        client_key = directory / "client key"
        host_key = directory / "host key"
        rotated_key = directory / "rotated host key"
        for key in (client_key, host_key, rotated_key):
            subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(key)], check=True)
        fixture = root / "src-tauri/tests/fixtures/linux-nvidia.txt"
        forced_command = "cat " + shlex.quote(str(fixture))
        escaped = forced_command.replace("\\", "\\\\").replace('"', '\\"')
        authorized = directory / "authorized_keys"
        authorized.write_text('command="' + escaped + '",no-port-forwarding,no-agent-forwarding,no-pty ' + client_key.with_suffix(".pub").read_text(), encoding="utf-8")
        authorized.chmod(0o600)
        with socket.socket() as reservation:
            reservation.bind(("127.0.0.1", 0))
            port = reservation.getsockname()[1]
        username = getpass.getuser()
        config = directory / "sshd_config"
        process = None
        log_handle = (directory / "sshd.log").open("w+", encoding="utf-8")

        def start(key):
            nonlocal process
            config.write_text(
                f'Port {port}\nListenAddress 127.0.0.1\nHostKey "{key}"\n'
                f'PidFile "{directory / "server.pid"}"\nAuthorizedKeysFile "{authorized}"\n'
                f'AllowUsers {username}\nStrictModes no\nPasswordAuthentication no\n'
                'KbdInteractiveAuthentication no\nPubkeyAuthentication yes\nUsePAM no\nLogLevel ERROR\n',
                encoding="utf-8",
            )
            process = subprocess.Popen([sshd, "-D", "-e", "-f", str(config)], stdout=log_handle, stderr=log_handle)
            for attempt in range(50):
                if process.poll() is not None:
                    log_handle.seek(0)
                    raise RuntimeError("Isolated sshd could not start: " + log_handle.read()[-1500:])
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=.2):
                        return
                except OSError:
                    time.sleep(.1)
            raise RuntimeError("Isolated sshd did not become ready")

        def stop():
            if process is not None:
                process.terminate()
                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()

        def phase(name):
            executable = root / "src-tauri/target/debug/examples/ssh_smoke"
            subprocess.run([str(executable), str(directory / "app data"), str(port), username, str(client_key), name], check=True, timeout=60)

        try:
            start(host_key)
            phase("initial")
            phase("known")
            trusted = (directory / "app data/known_hosts").read_bytes()
            stop()
            start(rotated_key)
            phase("mismatch")
            assert (directory / "app data/known_hosts").read_bytes() == trusted
            print("Host verification, collection, SQLite persistence and key-change rejection passed.")
        finally:
            stop()
            log_handle.close()


if __name__ == "__main__":
    main()
