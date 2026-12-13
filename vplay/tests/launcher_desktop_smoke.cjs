'use strict';

// Starts the actual WinForms/WebView2 desktop executable from an extracted package.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const net = require('node:net');
const os = require('node:os');
const path = require('node:path');
const {spawn, execFileSync} = require('node:child_process');
const {chromium} = require(process.env.VPLAY_PLAYWRIGHT ||
  'playwright');

const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
const powershell = path.join(process.env.SystemRoot || 'C:/Windows',
  'System32/WindowsPowerShell/v1.0/powershell.exe');

async function poll(check, description, processAlive = () => true) {
  const until = Date.now() + 15_000;
  while (Date.now() < until && processAlive()) {
    const result = await check();
    if (result) return result;
    await delay(100);
  }
  throw Error('Timed out waiting for ' + description);
}

async function unusedPort() {
  const server = net.createServer();
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  const port = server.address().port;
  await new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
  return port;
}

function nativeCommand(source, variables) {
  const script = '$ProgressPreference="SilentlyContinue"; $ErrorActionPreference="Stop";' + source;
  try {
    return execFileSync(powershell, ['-NoProfile', '-NonInteractive', '-EncodedCommand',
      Buffer.from(script, 'utf16le').toString('base64')], {
      encoding:'utf8', windowsHide:true, stdio:['ignore','pipe','pipe'],
      timeout:15_000, env:{...process.env,...variables}
    }).trim();
  } catch (error) {
    throw Error('Windows desktop check failed: ' + (error.stderr || error.message));
  }
}

function chooseNativeSave(pid, destination) {
  const result = nativeCommand([
    '$ErrorActionPreference = "Stop"',
    'Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes',
    '$root = [Windows.Automation.AutomationElement]::RootElement',
    '$dialogTitle = "V-Play 保存文件"',
    '$pidMatch = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ProcessIdProperty), ([int]$env:VPLAY_TEST_HOST_PID)',
    '$titleMatch = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), $dialogTitle',
    '$dialogMatch = New-Object Windows.Automation.AndCondition $pidMatch,$titleMatch',
    '$cursor = [Diagnostics.Stopwatch]::StartNew()',
    'do {',
    '  $dialog = $root.FindFirst([Windows.Automation.TreeScope]::Descendants, $dialogMatch)',
    '  if ($dialog) { break }',
    '  Start-Sleep -Milliseconds 100',
    '} while ($cursor.Elapsed.TotalSeconds -lt 8)',
    'if (-not $dialog) { throw "Native V-Play SaveFileDialog not found" }',
    'Add-Type -TypeDefinition @"',
    "using System;",
    "using System.Text;",
    "using System.Runtime.InteropServices;",
    "public static class SaveDialogControls {",
    "    private delegate bool WindowCallback(IntPtr handle, IntPtr state);",
    "    [DllImport(\"user32.dll\")]",
    "    private static extern bool EnumChildWindows(IntPtr parent, WindowCallback callback, IntPtr state);",
    "    [DllImport(\"user32.dll\", CharSet=CharSet.Unicode)]",
    "    private static extern int GetClassName(IntPtr handle, StringBuilder name, int length);",
    "    [DllImport(\"user32.dll\")]",
    "    private static extern int GetDlgCtrlID(IntPtr handle);",
    "    [DllImport(\"user32.dll\", EntryPoint=\"SendMessageTimeoutW\")]",
    "    private static extern IntPtr SendWindowCommand(IntPtr handle, uint message,",
    "        IntPtr wParam, IntPtr lParam, uint flags, uint timeout, out IntPtr result);",
    "    public static void Save(int dialogHandle, string file) {",
    "        IntPtr name = IntPtr.Zero, save = IntPtr.Zero;",
    "        EnumChildWindows(new IntPtr(dialogHandle), delegate(IntPtr handle, IntPtr state) {",
    "            int id = GetDlgCtrlID(handle);",
    "            var type = new StringBuilder(64);",
    "            GetClassName(handle, type, type.Capacity);",
    "            if (id == 1001 && type.ToString() == \"Edit\") name = handle;",
    "            if (id == 1 && type.ToString() == \"Button\") save = handle;",
    "            return name == IntPtr.Zero || save == IntPtr.Zero;",
    "        }, IntPtr.Zero);",
    "        if (name == IntPtr.Zero || save == IntPtr.Zero)",
    "            throw new InvalidOperationException(\"File name or Save button missing\");",
    "        IntPtr ignored;",
    "        const uint abortIfHung = 2, selectText = 0x00B1, typeCharacter = 0x0102, windowCommand = 0x0111;",
    "        SendWindowCommand(name, selectText, IntPtr.Zero, new IntPtr(-1), abortIfHung, 4000, out ignored);",
    "        foreach (char key in file) {",
    "            if (SendWindowCommand(name, typeCharacter, new IntPtr(key), new IntPtr(1), abortIfHung, 4000, out ignored) == IntPtr.Zero)",
    "                throw new InvalidOperationException(\"Could not type the file name\");",
    "        }",
    "        if (SendWindowCommand(new IntPtr(dialogHandle), windowCommand, new IntPtr(1), save, abortIfHung, 4000, out ignored) == IntPtr.Zero)",
    "            throw new InvalidOperationException(\"Could not invoke Save\");",
    "    }",
    "}",
    '"@',
    '[SaveDialogControls]::Save($dialog.Current.NativeWindowHandle, $env:VPLAY_TEST_SAVE_FILE)',
    'Write-Output "saved"',
  ].join('\n'), {VPLAY_TEST_HOST_PID:String(pid), VPLAY_TEST_SAVE_FILE:destination});
  assert.equal(result, 'saved');
}

async function main() {
  const packageDir = process.env.VPLAY_PACKAGE_DIR;
  assert.ok(packageDir, 'Set VPLAY_PACKAGE_DIR to the extracted Windows ZIP');
  const executable = path.join(packageDir, 'V-Play.exe');
  const exampleDir = path.join(packageDir, '示例', '分析固定局面');
  const visibleExample = path.join(exampleDir, 'F02.json');
  const deepExample = path.join(exampleDir, 'D10.json');
  const fixture = process.env.VPLAY_JGS_FIXTURE ||
    path.resolve(__dirname, '../../tests/fixtures/sample_layout_only.jgs');
  await fs.access(executable);
  await fs.access(visibleExample);
  await fs.access(deepExample);

  const probe = await fs.mkdtemp(path.join(os.tmpdir(), 'vplay-desktop-check-'));
  const debuggingPort = await unusedPort();
  const debugAddress = 'http://127.0.0.1:' + debuggingPort;
  const host = spawn(executable, [], {
    cwd:packageDir, stdio:'ignore',
    env:{...process.env, WEBVIEW2_USER_DATA_FOLDER:path.join(probe,'profile'),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port=' + debuggingPort}
  });
  let launchError;
  host.once('error', error => {launchError = error;});
  const alive = () => {
    if (launchError) throw launchError;
    return host.exitCode === null && host.signalCode === null;
  };

  try {
    await poll(async () => {
      try { return (await fetch(debugAddress + '/json/version')).ok; }
      catch { return false; }
    }, 'embedded WebView2', alive);
    const browser = await chromium.connectOverCDP(debugAddress, {noDefaults:true});
    const context = browser.contexts()[0];
    const page = await poll(() => context.pages().find(tab => /^http:\/\/127\.0\.0\.1:\d+\/$/.test(tab.url())),
      'a live board inside the desktop window', alive);
    const boardAddress = page.url();
    page.on('dialog', dialog => dialog.accept());
    await page.locator('#board [data-node-id="5"]').waitFor();
    assert.match(await page.locator('header h1').textContent(), /0\.2\.3/);
    assert.equal(await page.locator('#board [data-node-id]').count(), 129);
    const processes = nativeCommand([
      '$exe = Get-Process -Id ([int]$env:VPLAY_TEST_HOST_PID) -ErrorAction Stop',
      'if ($exe.MainWindowHandle -eq 0 -or $exe.MainWindowTitle -notlike "*V-Play*") { throw "Standalone window missing" }',
      '$filter = "ParentProcessId = " + $env:VPLAY_TEST_HOST_PID',
      'Get-CimInstance -ClassName Win32_Process -Filter $filter | Select-Object -ExpandProperty Name'
    ].join('\n'), {VPLAY_TEST_HOST_PID:String(host.pid)});
    assert.match(processes, /junqi-play\.exe/i);
    assert.doesNotMatch(processes, /^msedge\.exe$/im);

    if (process.env.VPLAY_ROOM_TEST_LAN) {
      await page.locator('#net-room-open').click();
      await page.locator('#net-room-accept').check();
      await page.locator('#net-room-create button').click();
      const invite = page.locator('#net-invite-links input').first();
      await invite.waitFor();
      assert.equal(new URL(await invite.inputValue()).hostname, process.env.VPLAY_ROOM_TEST_LAN);
      await page.locator('#net-room-stop').click();
      await page.locator('#net-room-hide').click();
    }

    const before = await fs.readFile(fixture);
    await page.locator('#jgs-file').setInputFiles(fixture);
    await page.locator('#jgs-source').waitFor();
    await page.locator('#position-evaluation[data-phase="ready"]').waitFor();
    const meter = await page.locator('#position-meter').getAttribute('aria-valuenow');
    assert.ok(meter !== null && Number.isFinite(Number(meter)));
    assert.match(await page.locator('#position-note').textContent(), /四暗|估/);
    assert.deepEqual(await fs.readFile(fixture), before);
    if (process.env.VPLAY_JGS_FIXTURE) {
      assert.match(await page.locator('#jgs-progress').textContent(), /344 手/);
      await page.locator('#view-open').click();
      await page.locator('#analysis-standard-rules').waitFor();
      const replayAuto = page.locator('#analysis-replay-auto-toggle');
      const waitForAnalysis = () => page.waitForResponse(response =>
        response.url().endsWith('/api/command') && response.request().postDataJSON().op === 'analysis_start');
      const opening = waitForAnalysis();
      await replayAuto.check();
      const openingRequest = (await opening).request().postDataJSON();
      assert.equal(openingRequest.rules_profile, 'standard');
      assert.equal(openingRequest.time_ms, 5000);
      assert.equal(openingRequest.max_depth, 4);
      await page.locator('#analysis-status[data-status="completed"]').waitFor();
      assert.match(await page.locator('#analysis-depth-done').textContent(), /4 层/);
      await page.locator('#analysis-best [data-analysis-preview]').first().click();
      await page.locator('#analysis-preview-controls:not([hidden])').waitFor();
      await page.locator('#analysis-preview-close').click();
      const following = waitForAnalysis();
      await page.locator('#next').click();
      const nextRequest = (await following).request().postDataJSON();
      assert.equal(nextRequest.root_seat, (openingRequest.root_seat + 1) % 4);
      await page.locator('#analysis-status[data-status="completed"]').waitFor();
      await replayAuto.uncheck();
    }

    await page.locator('#load').setInputFiles(visibleExample);
    await page.locator('#save').waitFor();
    const savedFile = path.join(probe, 'desktop-save.json');
    await page.locator('#save').click({noWaitAfter:true});
    try {
      chooseNativeSave(host.pid, savedFile);
    } catch (error) {
      console.error('Desktop exit during save:', host.exitCode, host.signalCode);
      throw error;
    }
    const savedText = await poll(async () => {
      try { return await fs.readFile(savedFile, 'utf8'); } catch { return null; }
    }, 'JSON exported via the native Save dialog', alive);
    assert.equal(JSON.parse(savedText).format, 'junqi-vplay');

    assert.equal(await page.locator('#analysis-fixture option[value="D10"]').count(), 1);
    await page.locator('#load').setInputFiles(deepExample);
    await page.locator('#message').filter({hasText:'D10.json'}).waitFor();
    assert.equal(await page.evaluate(() => window.VPlayBridge.getSnapshot().seat), 0,
      'a new position must not inherit the actor from the previous replay');
    await page.locator('#position-evaluation[data-phase="ready"]').waitFor();
    assert.equal(await page.locator('#analysis-standard-rules').isChecked(), true);
    await page.locator('#analysis-start').click();
    await page.locator('#analysis-status[data-status="completed"]').waitFor();
    assert.match(await page.locator('#analysis-depth-done').textContent(), /4 层/);
    await page.locator('#analysis-best [data-analysis-preview]').first().click();
    await page.locator('#analysis-preview-controls:not([hidden])').waitFor();
    assert.ok(Number(await page.locator('#analysis-preview-slider').getAttribute('max')) > 0);
    await page.locator('#analysis-preview-close').click();
    await page.locator('#analysis-standard-rules').uncheck();
    for (let seat = 0; seat < 4; seat++) {
      await page.locator('#analysis-order-' + seat).selectOption(String(seat));
    }
    await page.locator('#analysis-depth').selectOption('10');
    await page.locator('#analysis-budget').fill('100000');
    await page.locator('#analysis-start').click();
    await page.locator('#analysis-status[data-status="completed"]').waitFor();
    assert.match(await page.locator('#analysis-depth-done').textContent(), /10 层/);
    await page.locator('#analysis-best [data-analysis-preview]').first().click();
    await page.locator('#analysis-preview-controls:not([hidden])').waitFor();
    assert.equal(await page.locator('#analysis-preview-slider').getAttribute('max'), '10');
    const firstLine = await page.locator('#analysis-preview-summary').textContent();
    await page.locator('#analysis-preview-branch').selectOption({index:1});
    await page.waitForFunction((prev) => document.querySelector('#analysis-preview-summary').textContent !== prev
      && !document.querySelector('#analysis-preview-controls').hidden, firstLine);
    assert.equal(await page.locator('#analysis-preview-slider').getAttribute('max'), '10');
    await page.locator('#analysis-preview-close').click();

    nativeCommand([
      '$exe = Get-Process -Id ([int]$env:VPLAY_TEST_HOST_PID) -ErrorAction Stop',
      'if (-not $exe.CloseMainWindow()) { throw "Failed to close the desktop window" }',
    ].join('\n'), {VPLAY_TEST_HOST_PID:String(host.pid)});
    await poll(() => !alive(), 'desktop process exit');
    await poll(async () => {
      try { await fetch(boardAddress); return false; } catch { return true; }
    }, 'owned Rust service shutdown');
    console.log('Desktop WinForms + WebView2 passed: native window, JGS import, Windows file save, 10 completed layers, verified variation switching, and engine shutdown.');
  } finally {
    if (host.pid && alive()) host.kill();
  }
}

main().catch(error => {console.error(error); process.exitCode = 1;});
