using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;
using Microsoft.Win32.SafeHandles;

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Application.Run(new VPlayWindow());
    }
}

internal sealed class VPlayWindow : Form
{
    private readonly WebView2 view = new WebView2();
    private readonly Label status = new Label();
    private readonly EngineProcess engine = new EngineProcess();
    private bool closing;

    internal VPlayWindow()
    {
        Text = "四国军棋 V-Play";
        AutoScaleMode = AutoScaleMode.Dpi;
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(1360, 850);
        MinimumSize = new Size(880, 610);
        Size workingArea = Screen.PrimaryScreen.WorkingArea.Size;
        ClientSize = new Size(
            Math.Min(ClientSize.Width, workingArea.Width - 36),
            Math.Min(ClientSize.Height, workingArea.Height - 70));

        view.Dock = DockStyle.Fill;
        status.Dock = DockStyle.Fill;
        status.TextAlign = ContentAlignment.MiddleCenter;
        status.BackColor = Color.FromArgb(245, 248, 241);
        status.ForeColor = Color.FromArgb(32, 54, 43);
        status.Text = "正在启动 V-Play…";
        Controls.Add(view);
        Controls.Add(status);
        status.BringToFront();
        Shown += StartAsync;
    }

    private async void StartAsync(object sender, EventArgs e)
    {
        try
        {
            string userData = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                "V-Play", "WebView2");
            CoreWebView2Environment environment = await CoreWebView2Environment.CreateAsync(null, userData);
            if (closing) return;

            await view.EnsureCoreWebView2Async(environment);
            if (closing) return;

            Uri address = await engine.StartAsync();
            if (closing) return;

            CoreWebView2 core = view.CoreWebView2;
            core.Settings.IsStatusBarEnabled = false;
            core.Settings.AreDefaultContextMenusEnabled = false;
            core.Settings.AreDevToolsEnabled = false;
            core.NavigationStarting += delegate(object source, CoreWebView2NavigationStartingEventArgs args)
            {
                Uri next;
                if (!Uri.TryCreate(args.Uri, UriKind.Absolute, out next) || next != address)
                    args.Cancel = true;
            };
            core.NewWindowRequested += delegate(object source, CoreWebView2NewWindowRequestedEventArgs args)
            {
                args.Handled = true;
            };
            core.DownloadStarting += ChooseDownloadLocation;
            core.ProcessFailed += delegate(object source, CoreWebView2ProcessFailedEventArgs args)
            {
                if (args.ProcessFailedKind == CoreWebView2ProcessFailedKind.BrowserProcessExited
                    || args.ProcessFailedKind == CoreWebView2ProcessFailedKind.RenderProcessExited)
                    ShowError("桌面界面已中断。请关闭窗口后重新启动 V-Play。");
            };
            core.NavigationCompleted += delegate(object source, CoreWebView2NavigationCompletedEventArgs args)
            {
                if (args.IsSuccess) status.Hide();
                else ShowError("无法打开本机棋盘。请关闭窗口后重新启动 V-Play。");
            };
            core.Navigate(address.AbsoluteUri);
        }
        catch (WebView2RuntimeNotFoundException)
        {
            ShowError("未检测到 Microsoft Edge WebView2 Runtime。\n"
                + "请从 Microsoft WebView2 官网安装 Evergreen Runtime，再启动 V-Play。\n"
                + "developer.microsoft.com/microsoft-edge/webview2/");
        }
        catch (Exception ex)
        {
            ShowError("V-Play 启动失败。\n" + ex.Message);
        }
    }

    private void ShowError(string message)
    {
        if (closing) return;
        engine.Dispose();
        view.Hide();
        status.Text = message;
        status.Show();
    }

    private void ChooseDownloadLocation(object sender, CoreWebView2DownloadStartingEventArgs args)
    {
        string suggestedPath = args.ResultFilePath;
        CoreWebView2Deferral pending = args.GetDeferral();
        args.Handled = true;
        BeginInvoke(new Action(delegate
        {
            try
            {
                using (var dialog = new SaveFileDialog())
                {
                    dialog.Title = "V-Play 保存文件";
                    dialog.InitialDirectory = Path.GetDirectoryName(suggestedPath);
                    dialog.FileName = Path.GetFileName(suggestedPath);
                    dialog.DefaultExt = Path.GetExtension(suggestedPath).TrimStart('.');
                    dialog.Filter = "棋谱与分析文件 (*.json)|*.json|所有文件 (*.*)|*.*";
                    if (dialog.ShowDialog(this) == DialogResult.OK)
                        args.ResultFilePath = dialog.FileName;
                    else
                        args.Cancel = true;
                }
            }
            finally
            {
                pending.Complete();
            }
        }));
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        base.OnFormClosing(e);
        if (!e.Cancel)
        {
            closing = true;
            engine.Dispose();
        }
    }
}

internal sealed class EngineProcess : IDisposable
{
    private readonly StringBuilder errors = new StringBuilder();
    private Process process;
    private SafeFileHandle job;

    internal async Task<Uri> StartAsync()
    {
        string directory = AppDomain.CurrentDomain.BaseDirectory;
        string executable = Path.Combine(directory, "junqi-play.exe");
        if (!File.Exists(executable))
            throw new FileNotFoundException("缺少 junqi-play.exe。请将完整便携包解压到同一文件夹。", executable);

        job = EngineJob.Create();
        var ready = new TaskCompletionSource<Uri>(TaskCreationOptions.RunContinuationsAsynchronously);
        process = new Process();
        process.StartInfo = new ProcessStartInfo(executable, "--no-open")
        {
            WorkingDirectory = directory,
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8
        };
        process.StartInfo.EnvironmentVariables["VPLAY_DESKTOP_LAN_IPV4"] = FindPrivateLanAddress();
        process.OutputDataReceived += delegate(object sender, DataReceivedEventArgs e)
        {
            const string prefix = "LOCAL_URL=";
            Uri address;
            if (e.Data != null && e.Data.StartsWith(prefix, StringComparison.Ordinal)
                && Uri.TryCreate(e.Data.Substring(prefix.Length), UriKind.Absolute, out address)
                && address.Scheme == Uri.UriSchemeHttp && address.Host == "127.0.0.1"
                && address.Port > 0 && address.PathAndQuery == "/" && address.Fragment.Length == 0
                && address.UserInfo.Length == 0)
                ready.TrySetResult(address);
        };
        process.ErrorDataReceived += delegate(object sender, DataReceivedEventArgs e)
        {
            if (e.Data == null) return;
            lock (errors)
            {
                if (errors.Length < 2048) errors.AppendLine(e.Data);
            }
        };
        process.Exited += delegate { ready.TrySetResult(null); };
        process.EnableRaisingEvents = true;
        process.Start();
        EngineJob.Attach(job, process);
        process.BeginOutputReadLine();
        process.BeginErrorReadLine();

        Task completed = await Task.WhenAny(ready.Task, Task.Delay(TimeSpan.FromSeconds(15)));
        if (completed != ready.Task) throw new TimeoutException("本机军棋引擎启动超时。");
        Uri result = await ready.Task;
        if (result != null) return result;

        process.WaitForExit();
        lock (errors)
        {
            throw new InvalidOperationException(errors.Length == 0
                ? "本机军棋引擎提前退出。"
                : errors.ToString().Trim());
        }
    }

    private static string FindPrivateLanAddress()
    {
        string fallback = "";
        try
        {
            foreach (NetworkInterface adapter in NetworkInterface.GetAllNetworkInterfaces())
            {
                if (adapter.OperationalStatus != OperationalStatus.Up) continue;
                IPInterfaceProperties properties = adapter.GetIPProperties();
                foreach (UnicastIPAddressInformation unicast in properties.UnicastAddresses)
                {
                    IPAddress address = unicast.Address;
                    if (address.AddressFamily != AddressFamily.InterNetwork) continue;
                    byte[] octets = address.GetAddressBytes();
                    if (!(octets[0] == 10 || octets[0] == 192 && octets[1] == 168
                        || octets[0] == 172 && octets[1] >= 16 && octets[1] <= 31)) continue;
                    if (fallback.Length == 0) fallback = address.ToString();
                    foreach (GatewayIPAddressInformation gateway in properties.GatewayAddresses)
                    {
                        if (gateway.Address.AddressFamily == AddressFamily.InterNetwork
                            && !gateway.Address.Equals(IPAddress.Any)) return address.ToString();
                    }
                }
            }
        }
        catch (NetworkInformationException) { }
        return fallback;
    }

    public void Dispose()
    {
        if (job != null)
        {
            job.Dispose();
            job = null;
        }
        if (process != null)
        {
            try
            {
                if (!process.HasExited) process.Kill();
            }
            catch (InvalidOperationException) { }
            catch (Win32Exception) { }
            process.Dispose();
            process = null;
        }
    }
}

internal static class EngineJob
{
    [StructLayout(LayoutKind.Sequential)]
    private struct BasicLimits
    {
        public long PerProcessUserTimeLimit;
        public long PerJobUserTimeLimit;
        public uint LimitFlags;
        public UIntPtr MinimumWorkingSetSize;
        public UIntPtr MaximumWorkingSetSize;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint PriorityClass;
        public uint SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct IoCounters
    {
        public ulong ReadOperationCount;
        public ulong WriteOperationCount;
        public ulong OtherOperationCount;
        public ulong ReadTransferCount;
        public ulong WriteTransferCount;
        public ulong OtherTransferCount;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ExtendedLimits
    {
        public BasicLimits BasicLimitInformation;
        public IoCounters IoInfo;
        public UIntPtr ProcessMemoryLimit;
        public UIntPtr JobMemoryLimit;
        public UIntPtr PeakProcessMemoryUsed;
        public UIntPtr PeakJobMemoryUsed;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern SafeFileHandle CreateJobObject(IntPtr attributes, IntPtr name);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetInformationJobObject(
        SafeFileHandle job, int informationClass, ref ExtendedLimits information, uint size);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AssignProcessToJobObject(SafeFileHandle job, IntPtr process);

    internal static SafeFileHandle Create()
    {
        const int extendedLimitInformation = 9;
        const uint killOnJobClose = 0x2000;
        var limit = new ExtendedLimits();
        limit.BasicLimitInformation.LimitFlags = killOnJobClose;
        SafeFileHandle handle = CreateJobObject(IntPtr.Zero, IntPtr.Zero);
        if (handle.IsInvalid)
        {
            int error = Marshal.GetLastWin32Error();
            handle.Dispose();
            throw new Win32Exception(error);
        }
        if (!SetInformationJobObject(handle, extendedLimitInformation, ref limit,
            (uint)Marshal.SizeOf(typeof(ExtendedLimits))))
        {
            int error = Marshal.GetLastWin32Error();
            handle.Dispose();
            throw new Win32Exception(error);
        }
        return handle;
    }

    internal static void Attach(SafeFileHandle job, Process process)
    {
        if (!AssignProcessToJobObject(job, process.Handle))
            throw new Win32Exception(Marshal.GetLastWin32Error());
    }
}
