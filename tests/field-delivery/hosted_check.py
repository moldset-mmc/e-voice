"""Addressed writes to owned fixtures on an opted-in, disposable GitHub Windows VM ONLY."""
import argparse
import contextlib
import os
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid


PHRASE = 'Фраза 😀 '


def check(ok, reason):
    if not ok:
        raise RuntimeError(reason)


def guard():
    check(sys.platform == 'win32' and os.getenv('GITHUB_ACTIONS') == 'true'
          and os.getenv('RUNNER_ENVIRONMENT') == 'github-hosted'
          and os.getenv('RUNNER_OS') == 'Windows' and os.getenv('EVOICE_FIELD_CI') == 'disposable',
          'Refused: use a disposable GitHub-hosted Windows VM with explicit opt-in')


@contextlib.contextmanager
def probe(exe, hwnd, pid, *, reject_capture=False):
    import win32gui as gui
    from win32process import GetWindowThreadProcessId
    check(gui.GetForegroundWindow() == hwnd and GetWindowThreadProcessId(hwnd)[1] == pid,
          'Fixture is not the foreground window')
    child = subprocess.Popen([str(exe), str(hwnd), str(pid)], stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             creationflags=subprocess.CREATE_NO_WINDOW)
    messages = queue.Queue()

    def reader():
        try:
            for line in child.stdout:
                messages.put(line.strip())
        finally:
            messages.put(None)

    thread = threading.Thread(target=reader, daemon=True)
    thread.start()

    def receive():
        until = time.monotonic() + 10
        while time.monotonic() < until:
            gui.PumpWaitingMessages()  # Real native controls must service WM_GETTEXT etc.
            try:
                return messages.get(timeout=.005)
            except queue.Empty:
                pass
        raise TimeoutError('Probe timed out')

    def deliver():
        child.stdin.write(b'deliver\n')
        child.stdin.flush()
        return receive()

    try:
        first = receive()
        if reject_capture:
            check(first == b'REFUSED' and child.wait(3) == 0, 'Expected explicit capture refusal')
            yield None
        else:
            check(first == b'CAPTURED', 'Could not capture test field')
            yield deliver
            check(child.wait(3) == 0, 'Probe did not exit normally')
    finally:
        if child.poll() is None:
            child.kill()
        child.wait(5)
        thread.join(2)
        child.stdin.close()
        child.stdout.close()
        child.stderr.close()


def native(exe):
    import win32api
    import win32con as wc
    import win32gui as gui
    module = win32api.GetModuleHandle(None)
    pid = os.getpid()
    root = gui.CreateWindowEx(0, 'STATIC', 'EVoice private field fixture',
                              wc.WS_OVERLAPPEDWINDOW | wc.WS_VISIBLE, 40, 40, 550, 200,
                              0, 0, module, None)
    try:
        fields = [gui.CreateWindowEx(0, 'EDIT', '', wc.WS_CHILD | wc.WS_VISIBLE | wc.ES_AUTOHSCROLL,
                                     5, 5 + i*32, 500, 28, root, 100+i, module, None) for i in range(2)]
        gui.SetForegroundWindow(root)
        for i in range(10):
            idx = i % 2
            for h in fields:
                gui.SetWindowText(h, 'до😀после')
            gui.SetFocus(fields[idx])
            gui.SendMessage(fields[idx], wc.EM_SETSEL, 2, 4)
            with probe(exe, root, pid) as deliver:
                check(deliver() == b'VERIFIED', 'Native Edit refused stable input')
            check(gui.GetWindowText(fields[idx]) == 'до' + PHRASE + 'после'
                  and gui.GetWindowText(fields[1-idx]) == 'до😀после', 'Native destination mismatch')
        for mutation in ('sibling', 'caret', 'value'):
            gui.SetFocus(fields[0])
            gui.SendMessage(fields[0], wc.EM_SETSEL, 1, 1)
            with probe(exe, root, pid) as deliver:
                if mutation == 'sibling':
                    gui.SetFocus(fields[1])
                elif mutation == 'caret':
                    gui.SendMessage(fields[0], wc.EM_SETSEL, 0, 0)
                else:
                    gui.SetWindowText(fields[0], 'уже изменено')
                before = list(map(gui.GetWindowText, fields))
                check(deliver() == b'UNVERIFIED' and list(map(gui.GetWindowText, fields)) == before,
                      'Stale native snapshot allowed a write')
        for style in (wc.ES_READONLY, wc.ES_PASSWORD):
            denied = gui.CreateWindowEx(0, 'EDIT', 'fixed', wc.WS_CHILD | wc.WS_VISIBLE | style,
                                        5, 80, 250, 28, root, 103, module, None)
            try:
                gui.SetFocus(denied)
                with probe(exe, root, pid, reject_capture=True):
                    pass
                check(gui.GetWindowText(denied) == 'fixed', 'Refused field changed')
            finally:
                gui.DestroyWindow(denied)
        # A standard Edit reused across pages can keep its HWND, value and caret.
        # The appearance of a tab strip makes this native host ineligible.
        import ctypes
        ctypes.windll.comctl32.InitCommonControls()
        tabs = gui.CreateWindowEx(0, 'SysTabControl32', '', wc.WS_CHILD | wc.WS_VISIBLE,
                                  5, 110, 250, 28, root, 104, module, None)
        try:
            gui.SetFocus(fields[0])
            with probe(exe, root, pid, reject_capture=True):
                pass
        finally:
            gui.DestroyWindow(tabs)
        print('Native Edit: 10/10 exact field and sibling; six unsafe cases refused', flush=True)
    finally:
        gui.DestroyWindow(root)


def browser(exe):
    import win32gui as gui
    from win32process import GetWindowThreadProcessId
    from selenium import webdriver
    from selenium.webdriver.edge.service import Service
    # Explicit path: no Selenium Manager download or use of an existing browser session.
    driver = shutil.which('msedgedriver.exe')
    check(driver, 'Provide matching msedgedriver.exe on PATH')
    marker = 'EVoice-QA-' + uuid.uuid4().hex
    with tempfile.TemporaryDirectory() as tmp:
        page = Path(tmp, 'fields.html')
        page.write_text(f'<title>{marker}</title><input id="a"><input id="b"><input id="p" type="password">',
                        encoding='utf-8')
        options = webdriver.EdgeOptions()
        for opt in [f'--user-data-dir={Path(tmp, "profile")}', '--force-renderer-accessibility',
                    '--enable-features=UiaProvider', '--no-first-run']:
            options.add_argument(opt)
        with webdriver.Edge(service=Service(executable_path=driver), options=options) as edge:
            edge.get(page.as_uri())
            tab0 = edge.current_window_handle
            edge.switch_to.new_window('tab')
            edge.get(page.as_uri())
            tab1 = edge.current_window_handle
            js = edge.execute_script

            def select(tab, field):
                edge.switch_to.window(tab)
                js('window.focus(); document.getElementById(arguments[0]).focus()', field)
                check(js('return document.hasFocus() && document.activeElement.id') == field, 'DOM lost focus')

            def values(tab):
                edge.switch_to.window(tab)
                return js('return [a.value,b.value,p.value]')

            def reset(tab):
                edge.switch_to.window(tab)
                js('a.value=b.value=p.value=""')

            def target():
                hwnd = gui.GetForegroundWindow()
                check(gui.GetClassName(hwnd).startswith('Chrome_WidgetWin_') and marker in gui.GetWindowText(hwnd),
                      'Not the private Edge fixture')
                return hwnd, GetWindowThreadProcessId(hwnd)[1]

            for i in range(10):
                tab, other = (tab0, tab1) if i % 2 else (tab1, tab0)
                idx = i // 2 % 2
                reset(tab)
                reset(other)
                select(tab, 'ab'[idx])
                with probe(exe, *target()) as deliver:
                    check(deliver() == b'VERIFIED', 'Browser rejected stable empty DOM input')
                expected = ['', '', '']
                expected[idx] = PHRASE
                check(values(tab) == expected and values(other) == ['', '', ''], 'Wrong field/tab received text')
            for mutation in ('sibling', 'tab', 'value', 'replaced-node'):
                reset(tab0)
                reset(tab1)
                select(tab0, 'a')
                pinned = target()
                with probe(exe, *pinned) as deliver:
                    if mutation == 'sibling':
                        select(tab0, 'b')
                    elif mutation == 'tab':
                        select(tab1, 'a')
                    elif mutation == 'value':
                        js('a.value="user"')
                    else:
                        js('a.replaceWith(a.cloneNode()); document.getElementById("a").focus()')
                    check(target() == pinned, 'Negative case must use the same top-level HWND/PID')
                    check(deliver() == b'UNVERIFIED', 'Stale DOM target reported success')
                check(values(tab0) == (['user', '', ''] if mutation == 'value' else ['', '', ''])
                      and values(tab1) == ['', '', ''], 'Stale DOM target wrote to a field')
            for field in ('a', 'p'):
                select(tab0, field)
                js('a.value="existing"')
                with probe(exe, *target(), reject_capture=True):
                    pass
            print('Edge: 10/10 exact DOM field, sibling and other tab; six unsafe cases refused', flush=True)


def main():
    guard()
    parser = argparse.ArgumentParser()
    parser.add_argument('--probe', required=True, type=Path)
    parser.add_argument('--mode', choices=['native', 'browser', 'both'], default='both')
    args = parser.parse_args()
    if args.mode != 'browser':
        native(args.probe.resolve(strict=True))
    if args.mode != 'native':
        browser(args.probe.resolve(strict=True))


if __name__ == '__main__':
    main()
