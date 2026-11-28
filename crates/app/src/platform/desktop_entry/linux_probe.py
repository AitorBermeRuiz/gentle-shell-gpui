"""Run against the isolated desktop_entry::run harness, never a real app install.

Usage: python3 linux_probe.py HARNESS PACKAGED_ICON
Run as root in a disposable Linux container with gio and desktop-file-utils.
The harness must honor PROBE_STALE_EXE=unlink or chmod before calling run().
"""

import os
from pathlib import Path
import resource
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

HARNESS, PACKAGED_ICON = map(Path, sys.argv[1:])
ENTRY = Path("applications/gentle-shell-gpui.desktop")
ICON = Path("icons/hicolor/512x512/apps/gentle-shell-gpui.png")
NOBODY = {"user": 65534, "group": 65534, "extra_groups": []}


def restrict_writes():
    signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
    resource.setrlimit(resource.RLIMIT_FSIZE, (160, 160))


def command(argv, env, **options):
    return subprocess.run(argv, env=env, capture_output=True, text=True, **options)


def expect(result, status, message):
    assert result.returncode == status, result
    output = result.stdout if status == 0 else result.stderr
    assert message in output, result


def fixture(root, name="Gentle Shell"):
    app = root / name
    app.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(HARNESS, app)
    home, data, log = [root / p for p in ("home", "data", "logged")]
    home.mkdir()
    env = dict(os.environ, HOME=str(home), XDG_DATA_HOME=str(data), PROBE_LOG=str(log))
    return app, data, log, env


def snapshot(data):
    return {p: (data / p).read_bytes() for p in (ENTRY, ICON) if (data / p).is_file()}


def assert_clean(data):
    assert not list(data.rglob(".gentle-launcher-*")), list(data.rglob("*"))


def short_write(root, kind):
    app, data, _, env = fixture(root)
    if kind == "entry":
        icon = data / ICON
        icon.parent.mkdir(parents=True)
        shutil.copy2(PACKAGED_ICON, icon)
    elif kind == "relocate":
        expect(command([app, "install"], env), 0, "Desktop entry installed")
        app = root / "moved Gentle Shell"
        shutil.copy2(HARNESS, app)
    before = snapshot(data)
    expect(command([app, "install"], env, preexec_fn=restrict_writes), 1, "File too large")
    assert snapshot(data) == before, sorted(snapshot(data))
    assert_clean(data)
    expect(command([app, "install"], env), 0, "Desktop entry installed")
    assert set(snapshot(data)) == {ICON, ENTRY}
    assert f'Exec="{app}" %f' in (data / ENTRY).read_text()
    assert_clean(data)


def denied(root, kind):
    app, data, _, env = fixture(root)
    if kind == "install":
        denied_parent = (data / ENTRY).parent
        denied_parent.mkdir(parents=True)
        (data / ICON).parent.mkdir(parents=True)
        (data / ICON).parent.chmod(0o777)
    else:
        expect(command([app, "install"], env), 0, "Desktop entry installed")
        if kind == "install-sticky":
            (data / ICON).unlink()
            (data / ICON).parent.chmod(0o777)
            denied_parent = (data / ENTRY).parent
            app = root / "moved Gentle Shell"
            shutil.copy2(HARNESS, app)
        else:
            (data / ENTRY).parent.chmod(0o777)
            denied_parent = (data / ICON).parent
    # Sticky + writable allows staging but denies moving the root-owned file.
    sticky = kind.endswith("sticky")
    denied_parent.chmod(0o1777 if sticky else 0o555)
    before = snapshot(data)
    action = kind.split("-")[0]
    expect(
        command([app, action], env, **NOBODY),
        1,
        "not permitted" if sticky else "Permission denied",
    )
    assert snapshot(data) == before, sorted(snapshot(data))
    assert_clean(data)
    denied_parent.chmod(0o755)
    expect(
        command([app, action], env),
        0,
        "Desktop entry installed" if action == "install" else "Desktop entry removed",
    )
    assert set(snapshot(data)) == ({ICON, ENTRY} if action == "install" else set())
    assert_clean(data)


def launch(root, name):
    app, data, log, env = fixture(root, name)
    arg = root / "notes %f and spaces.txt"
    arg.write_text("harmless")
    expect(command([app, "install"], env), 0, "Desktop entry installed")
    desktop = data / ENTRY
    validated = command(["desktop-file-validate", desktop], env)
    expect(command(["update-desktop-database", desktop.parent], env), 0, "")
    launched = command(["gio", "launch", desktop, arg], env)
    if "=" in name and "%" not in name:
        exec_line = next(line for line in desktop.read_text().splitlines() if line.startswith("Exec="))
        assert exec_line.startswith("Exec=/usr/bin/nice -n 0 -- "), (exec_line, validated, launched)
    expect(validated, 0, "")
    expect(launched, 0, "")
    expected = os.fsencode(arg) + b"\0"
    for _ in range(100):
        if log.exists() and log.read_bytes() == expected:
            return
        time.sleep(0.01)
    raise AssertionError(f"Expected {expected!r}, got {log.read_bytes() if log.exists() else None!r}")


def serialized(root, _):
    app, data, _, env = fixture(root)
    expect(command([app, "remove"], env), 0, "Desktop entry removed")
    assert not data.exists()
    data.mkdir()
    for action, expected in (("install", {ENTRY, ICON}), ("remove", set())):
        before = snapshot(data)
        identity = data.stat()
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as gate:
            gate.bind(f"\0gentle-shell-gpui-launcher:{identity.st_dev}:{identity.st_ino}")
            children = [subprocess.Popen([app, action], env=env) for _ in range(2)]
            time.sleep(0.2)
            blocked = all(child.poll() is None for child in children)
            unchanged = snapshot(data) == before
        statuses = [child.wait(timeout=5) for child in children]
        assert statuses == [0, 0], statuses
        assert blocked and unchanged, f"{action} bypassed the data directory lock"
        assert set(snapshot(data)) == expected
        expect(command([app, action], env), 0, "Desktop entry ")
        assert set(snapshot(data)) == expected


def traverse_only(root, _):
    app, data, _, env = fixture(root)
    for dest in (ENTRY, ICON):
        parent = (data / dest).parent
        parent.mkdir(parents=True)
        parent.chmod(0o777)
    data.chmod(0o111)
    try:
        expect(command([app, "install"], env, **NOBODY), 0, "Desktop entry installed")
        assert set(snapshot(data)) == {ENTRY, ICON}
        expect(command([app, "remove"], env, **NOBODY), 0, "Desktop entry removed")
        assert not snapshot(data)
    finally:
        data.chmod(0o755)


def mixed(root, _):
    app, data, _, env = fixture(root)
    data.mkdir()
    alias = root / "data-alias"
    alias.symlink_to(data, target_is_directory=True)
    ready = root / "cache-started"
    tools = root / "tools"
    tools.mkdir()
    hook = tools / "update-desktop-database"
    hook.write_text('#!/bin/sh\n: > "$PROBE_READY"\nIFS= read -r _\nexec "$PROBE_CACHE" "$@"\n')
    hook.chmod(0o755)
    install_env = dict(env, PATH=f"{tools}:{env['PATH']}", PROBE_READY=str(ready),
                       PROBE_CACHE=shutil.which("update-desktop-database"))
    capture = dict(stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    install = subprocess.Popen([app, "install"], env=install_env, stdin=subprocess.PIPE, **capture)
    remove = None
    try:
        for _ in range(500):
            if ready.exists() or install.poll() is not None:
                break
            time.sleep(0.01)
        assert ready.exists(), "Install did not reach the cache hook"
        assert set(snapshot(data)) == {ENTRY, ICON}
        remove = subprocess.Popen([app, "remove"], env=dict(env, XDG_DATA_HOME=str(alias)), **capture)
        time.sleep(0.2)
        blocked = remove.poll() is None
        during = set(snapshot(data))
    finally:
        out, err = install.communicate(input="\n", timeout=5)
        installed = subprocess.CompletedProcess(install.args, install.returncode, out, err)
        if remove is not None:
            out, err = remove.communicate(timeout=5)
            removed = subprocess.CompletedProcess(remove.args, remove.returncode, out, err)
    expect(installed, 0, "Desktop entry installed")
    expect(removed, 0, "Desktop entry removed")
    assert blocked and during == {ENTRY, ICON}, "Remove bypassed the active Install"
    assert not snapshot(data)
    assert_clean(data)


def stale(root, mode):
    app, data, _, env = fixture(root)
    expect(command([app, "install"], env), 0, "Desktop entry installed")
    moved = root / "stale binary"
    shutil.copy2(app, moved)
    before = snapshot(data)
    result = command([moved, "install"], dict(env, PROBE_STALE_EXE=mode))
    assert snapshot(data) == before, result
    expect(result, 1, "Restart Gentle Shell")
    expect(command([app, "remove"], dict(env, PROBE_STALE_EXE="unlink")), 0, "Desktop entry removed")
    assert not snapshot(data)


cases = (
    [(serialized, None), (traverse_only, None), (mixed, None), (stale, "unlink"), (stale, "chmod")]
    + [(short_write, k) for k in ("icon", "entry", "relocate")]
    + [(denied, k) for k in ("install", "install-sticky", "remove-denied", "remove-sticky")]
    + [(launch, name) for name in (
        "Gentle Shell",
        "Gentle 100% Shell",
        "folder%/Gentle Shell",
        "Gentle %f Shell",
        "Gentle = Shell",
        'Gentle %f = "quotes" $`\\ Shell',
    )]
)
failures = 0
for check, arg in cases:
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        root.chmod(0o755)
        try:
            check(root, arg)
        except AssertionError as exc:
            print(f"FAIL {check.__name__}: {arg}: {exc}")
            failures += 1
        else:
            print(f"PASS {check.__name__}: {arg}")
print(f"{len(cases) - failures} passed, {failures} failed")
sys.exit(bool(failures))
