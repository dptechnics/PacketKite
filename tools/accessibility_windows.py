"""Probe only the test process on a private desktop with Windows UI Automation."""
import os
import sys
import time
from pathlib import Path
import workspace_windows as win


def probe():
    if len(sys.argv) > 1:
        win.root = Path(sys.argv[1]).resolve()
    shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell"
    args = ["-NoProfile", "-NonInteractive", "-Command"]
    control = win.launch(str(shell), args=args+["""
        Add-Type -AssemblyName System.Windows.Forms
        $form = New-Object Windows.Forms.Form
        $form.Text = 'PacketKite positive control'
        $button = New-Object Windows.Forms.Button
        $button.Text = 'Test button'
        $form.Controls.Add($button)
        [Windows.Forms.Application]::Run($form)
    """])
    try:
        inspect_app(shell, args, win.wait(control), control.pid)
    finally:
        win.stop(control)


def inspect_app(shell, args, reference, pid):
    app = win.launch("packetkite")
    try:
        hwnd = win.wait(app)
        time.sleep(2)
        print("DPI", win.u.GetDpiForWindow(hwnd), "memory bytes", win.mem(app))
        command = f"""
        $ErrorActionPreference = 'Stop'
        trap {{ $_ | Out-File -Encoding utf8 ./error.txt; exit 1 }}
        Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
        $ref = [Windows.Automation.AutomationElement]::FromHandle([IntPtr]{reference})
        if ($ref.Current.ProcessId -ne {pid}) {{ throw 'Wrong control process' }}
        $descendants = $ref.FindAll([Windows.Automation.TreeScope]::Descendants,
                               [Windows.Automation.Condition]::TrueCondition)
        $referenceTypes = foreach ($d in $descendants) {{ $d.Current.ControlType.ProgrammaticName + ' ' + $d.Current.Name }}
        if (-not ($referenceTypes -like '* Test button')) {{ throw ('Unexpected reference ' + $referenceTypes) }}
        $root = [Windows.Automation.AutomationElement]::FromHandle([IntPtr]{hwnd})
        if ($root.Current.ProcessId -ne {app.pid}) {{ throw 'Wrong process' }}
        $items = $root.FindAll([Windows.Automation.TreeScope]::Descendants,
                               [Windows.Automation.Condition]::TrueCondition)
        $types = foreach ($item in $items) {{ $item.Current.ControlType.ProgrammaticName }}
        @($referenceTypes, $root.Current.ControlType.ProgrammaticName, $items.Count, $types) |
            Out-File -Encoding utf8 -FilePath ./tree.txt
        """
        child = win.launch(str(shell), args=args+[command])
        try:
            if child.communicate(timeout=15):
                raise RuntimeError((win.private / "error.txt").read_text(encoding="utf-8-sig"))
        finally:
            if child.poll() is None:
                child.kill()
                child.communicate()
        print("Reference control, PacketKite root, child count and child types")
        print((win.private / "tree.txt").read_text(encoding="utf-8-sig"))
    finally:
        win.stop(app)


if __name__ == "__main__":
    try:
        probe()
    finally:
        win.session.cleanup()
        win.u.CloseDesktop(win.t.HANDLE(win.desk))
