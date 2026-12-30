# Monitor Input Switcher - switches monitor inputs with DDC/CI (VCP code 0x60).
# Windows PowerShell 5.1, no modules, no admin rights. See README.md.
param(
    [switch]$Minimized,   # start in the tray (used by the Windows startup shortcut)
    [switch]$DryRun       # never send a switch command, only pretend to
)

# Lets WPF redraw sharply on each monitor's own scaling. Must be set before WPF loads.
[AppContext]::SetSwitch('Switch.System.Windows.DoNotScaleForDpiChanges', $false)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, PresentationFramework, PresentationCore, WindowsBase
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Net;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

public class MonInfo {
    public string Instance;          // same format as WMI, e.g. DISPLAY\DEL4240\4&ca61dd6&1&UID12615_0
    public string Description;
    public int X;
    public int Current = -1;         // VCP 0x60, -1 = could not read
    public string Caps = "";
    public string Error = "";
    internal IntPtr Handle;
}

public class SwitchResult {
    public string Instance;
    public int Value;
    public bool Found, Sent;
    public int ReadBack = -1;
    public string Error = "";
}

public static class Ddc {
    const byte InputSource = 0x60;
    static readonly object Gate = new object();          // one DDC/CI job at a time

    static Task<T> Run<T>(Func<T> work) {
        return Task.Factory.StartNew(() => { lock (Gate) return work(); });
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct PhysicalMonitor { public IntPtr Handle; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Description; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct MonitorInfoEx { public int Size, L, T, R, B, WL, WT, WR, WB; public uint Flags; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Device; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct DisplayDevice {
        public int Size;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Name;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Text;
        public uint Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Id;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Key;
    }
    delegate bool MonitorProc(IntPtr monitor, IntPtr dc, IntPtr rect, IntPtr data);

    [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonitorProc proc, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetMonitorInfoW(IntPtr monitor, ref MonitorInfoEx info);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplayDevicesW(string device, uint index, ref DisplayDevice dd, uint flags);
    [DllImport("dxva2.dll", SetLastError = true)] static extern bool GetNumberOfPhysicalMonitorsFromHMONITOR(IntPtr monitor, out uint count);
    [DllImport("dxva2.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool GetPhysicalMonitorsFromHMONITOR(IntPtr monitor, uint count, [Out] PhysicalMonitor[] monitors);
    [DllImport("dxva2.dll")] static extern bool DestroyPhysicalMonitor(IntPtr handle);
    [DllImport("dxva2.dll", SetLastError = true)] static extern bool SetVCPFeature(IntPtr handle, byte code, uint value);
    [DllImport("dxva2.dll", SetLastError = true)] static extern bool GetVCPFeatureAndVCPFeatureReply(IntPtr handle, byte code, IntPtr type, out uint current, out uint max);
    [DllImport("dxva2.dll", SetLastError = true)] static extern bool GetCapabilitiesStringLength(IntPtr handle, out uint length);
    [DllImport("dxva2.dll", SetLastError = true, CharSet = CharSet.Ansi)] static extern bool CapabilitiesRequestAndCapabilitiesReply(IntPtr handle, StringBuilder text, uint length);

    // Runs a DDC/CI call up to 'tries' times. Returns "" on success, else the error.
    static string Retry(int tries, int delay, Func<bool> call) {
        string error = "";
        for (int i = 0; i < tries; i++) {
            if (i > 0) Thread.Sleep(delay);
            if (call()) return "";
            error = "0x" + Marshal.GetLastWin32Error().ToString("X");
        }
        return error;
    }

    static int Read(IntPtr handle, out string error) {
        uint current = 0, max = 0;
        error = Retry(3, 200, () => GetVCPFeatureAndVCPFeatureReply(handle, InputSource, IntPtr.Zero, out current, out max));
        // Only the low byte is the input number; some monitors (Dell) put a copy in the high byte.
        return error == "" ? (int)(current & 0xFF) : -1;
    }

    static string Write(IntPtr handle, int value) {
        return Retry(3, 200, () => SetVCPFeature(handle, InputSource, (uint)value));
    }

    // Opens every monitor Windows currently knows. Call Close when done.
    static List<MonInfo> Open() {
        var list = new List<MonInfo>();
        EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, (monitor, dc, rect, data) => {
            var info = new MonitorInfoEx(); info.Size = Marshal.SizeOf(info);
            uint count;
            if (!GetMonitorInfoW(monitor, ref info) || !GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, out count) || count == 0) return true;
            var physical = new PhysicalMonitor[count];
            if (!GetPhysicalMonitorsFromHMONITOR(monitor, count, physical)) return true;

            var ids = new List<string>();
            for (uint i = 0; ; i++) {
                var dd = new DisplayDevice(); dd.Size = Marshal.SizeOf(dd);
                if (!EnumDisplayDevicesW(info.Device, i, ref dd, 1)) break;
                if ((dd.Flags & 1) == 0) continue;      // not active
                var p = dd.Id.Split('#');                // \\?\DISPLAY#DEL4240#4&..&UID1#{guid}
                ids.Add(p.Length >= 3 ? "DISPLAY\\" + p[1] + "\\" + p[2] + "_0" : dd.Id);
            }
            for (int i = 0; i < count; i++)
                list.Add(new MonInfo { Handle = physical[i].Handle, Description = physical[i].Description, X = info.L,
                    Instance = i < ids.Count ? ids[i] : info.Device + "#" + i });
            return true;
        }, IntPtr.Zero);
        return list;
    }

    static void Close(List<MonInfo> list) { foreach (var m in list) DestroyPhysicalMonitor(m.Handle); }

    static MonInfo Find(List<MonInfo> list, string instance) {
        return list.FirstOrDefault(m => string.Equals(m.Instance, instance, StringComparison.OrdinalIgnoreCase));
    }

    // Reads the current input of each monitor. Capabilities are slow, so they are skipped for monitors in 'known'.
    public static Task<MonInfo[]> Scan(string[] ignore, string[] known) {
        return Run(() => {
            var all = Open();
            try {
                var result = all.Where(m => !ignore.Contains(m.Instance, StringComparer.OrdinalIgnoreCase)).OrderBy(m => m.X).ToArray();
                foreach (var m in result) {
                    m.Current = Read(m.Handle, out m.Error);
                    if (m.Error != "" || known.Contains(m.Instance, StringComparer.OrdinalIgnoreCase)) continue;
                    var handle = m.Handle;
                    StringBuilder text = null;
                    string error = Retry(3, 300, () => {
                        uint length;
                        if (!GetCapabilitiesStringLength(handle, out length) || length == 0) return false;
                        text = new StringBuilder((int)length);
                        return CapabilitiesRequestAndCapabilitiesReply(handle, text, length);
                    });
                    if (error == "") m.Caps = text.ToString();
                }
                return result;
            } finally { Close(all); }
        });
    }

    public static Task<SwitchResult[]> Switch(string[] instances, int[] values, bool dryRun) {
        return Run(() => {
            var results = instances.Select((id, i) => new SwitchResult { Instance = id, Value = values[i] }).ToArray();
            var all = Open();                            // every handle first, before any monitor changes
            try {
                foreach (var r in results) {
                    var m = Find(all, r.Instance);
                    if (m == null) continue;
                    r.Found = true;
                    if (dryRun) { r.Sent = true; r.ReadBack = r.Value; continue; }
                    r.Error = Write(m.Handle, r.Value);
                    r.Sent = r.Error == "";
                }
                if (dryRun || !results.Any(r => r.Sent)) return results;
                Thread.Sleep(1500);
                foreach (var r in results.Where(x => x.Sent)) {
                    var handle = Find(all, r.Instance).Handle;
                    for (int i = 0; i < 4 && r.ReadBack != r.Value; i++) {
                        if (i > 0) Thread.Sleep(700);
                        string ignored; r.ReadBack = Read(handle, out ignored);
                    }
                }
                return results;
            } finally { Close(all); }
        });
    }

    // Sends one monitor away, then tries to bring it back while the other input is active.
    // Returns "yes", "no", or "?<reason>" when the test proves nothing.
    public static Task<string> TestReturn(string instance, int away, int home, bool dryRun) {
        return Run(() => {
            if (dryRun) { Thread.Sleep(500); return "?Dry run, nothing was sent."; }
            var before = Open();
            var after = new List<MonInfo>();
            try {
                string error;
                var m = Find(before, instance);
                if (m == null) return "?The monitor is not reachable.";
                if (Read(m.Handle, out error) != home) return "?The monitor is not showing this computer.";
                error = Write(m.Handle, away);
                if (error != "") return "?The switch command failed (" + error + ").";
                Thread.Sleep(3000);
                if (Read(m.Handle, out error) == home) return "?The monitor did not leave its input, or came back by itself.";
                Thread.Sleep(5000);

                after = Open();                          // Windows may have re-created the monitor
                var target = Find(after, instance) ?? m;
                if (Read(target.Handle, out error) == home) return "?The monitor came back by itself (no signal on the other input?).";
                for (int i = 0; i < 5; i++) {
                    bool sent = Write(target.Handle, home) == "";
                    Thread.Sleep(2000);
                    if (sent && Read(target.Handle, out error) == home) return "yes";
                }
                return "no";
            } finally { Close(before); Close(after); }
        });
    }
}

public static class Usb {
    [DllImport("cfgmgr32.dll", CharSet = CharSet.Unicode)] static extern int CM_Get_Device_ID_List_SizeW(out uint length, string filter, uint flags);
    [DllImport("cfgmgr32.dll", CharSet = CharSet.Unicode)] static extern int CM_Get_Device_ID_ListW(string filter, char[] buffer, uint length, uint flags);
    // Ids of the USB devices connected right now.
    public static string[] Present() {
        uint length;
        if (CM_Get_Device_ID_List_SizeW(out length, "USB", 0x101) != 0) return null;
        var buffer = new char[length];
        if (CM_Get_Device_ID_ListW("USB", buffer, length, 0x101) != 0) return null;
        return new string(buffer).Split(new[] { '\0' }, StringSplitOptions.RemoveEmptyEntries);
    }
}

// Finds a product photo of a monitor from its model name and cuts out the white background.
public static class Photo {
    // Bing's thumbnail address answers a search with one picture. Only the model name is sent.
    static readonly string[] Searches = { "{0} monitor front view white background", "{0} monitor front", "{0} monitor",
        "{0} computer monitor screen front official product photo", "{0} display front png", "{0} monitor stand front screen on" };

    class Candidate { public byte[] Png; public double Score; }

    // Saves the best picture to 'file'. 'index' picks the 2nd, 3rd... best instead. False when nothing usable was found.
    public static Task<bool> Fetch(string model, string file, int index) {
        return Task.Factory.StartNew(() => {
            ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
            var found = Searches.Select(s => Task.Factory.StartNew(() => Load(string.Format(s, model)), TaskCreationOptions.LongRunning)).ToArray();
            Task.WaitAll(found);
            var best = found.Select(t => t.Result).Where(c => c != null).GroupBy(c => Math.Round(c.Score, 2)).Select(g => g.First()).OrderByDescending(c => c.Score).ToArray();
            if (best.Length == 0) return false;
            Directory.CreateDirectory(Path.GetDirectoryName(file));
            File.WriteAllBytes(file, best[index % best.Length].Png);
            return true;
        });
    }

    static Candidate Load(string search) {
        try {
            var request = (HttpWebRequest)WebRequest.Create("https://tse1.mm.bing.net/th?q=" + Uri.EscapeDataString(search) + "&w=600&h=450&c=0&rs=1&p=0&adlt=strict");
            request.Timeout = 10000; request.ReadWriteTimeout = 10000;
            using (var response = request.GetResponse())
            using (var stream = response.GetResponseStream())
            using (var data = new MemoryStream()) {
                stream.CopyTo(data);
                using (var image = Image.FromStream(data)) return Cut(image);
            }
        } catch { return null; }          // offline, blocked or not a picture: the app draws the monitor instead
    }

    static Candidate Cut(Image image) {
        int w = image.Width, h = image.Height;
        if (w < 150 || h < 100) return null;
        var px = new int[w * h];
        using (var b = new Bitmap(w, h, PixelFormat.Format32bppArgb)) {
            using (var g = Graphics.FromImage(b)) { g.Clear(Color.White); g.DrawImage(image, 0, 0, w, h); }
            var bits = b.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            Marshal.Copy(bits.Scan0, px, 0, px.Length); b.UnlockBits(bits);
        }
        Func<int, int> low = c => Math.Min((c >> 16) & 255, Math.Min((c >> 8) & 255, c & 255));

        // 1. Background = near-white pixels connected to the border.
        var part = new int[w * h];               // -1 background, 0 not visited, 1.. object number
        var queue = new Queue<int>(); int border = 0, white = 0;
        for (int y = 0; y < h; y++) for (int x = 0; x < w; x++) {
            if (x > 0 && y > 0 && x < w - 1 && y < h - 1) continue;
            border++; int i = y * w + x;
            if (low(px[i]) > 238) { white++; if (part[i] == 0) { part[i] = -1; queue.Enqueue(i); } }
        }
        if (white < border * 0.8) return null;   // a photo of a room, not a product picture
        Action<Func<int, bool>, int> fill = (accept, mark) => {
            while (queue.Count > 0) {
                int i = queue.Dequeue(), x = i % w;
                foreach (int n in new[] { x > 0 ? i - 1 : -1, x < w - 1 ? i + 1 : -1, i - w, i + w })
                    if (n >= 0 && n < px.Length && part[n] == 0 && accept(n)) { part[n] = mark; queue.Enqueue(n); }
            }
        };
        fill(n => low(px[n]) > 238, -1);

        // 2. Keep only the biggest object, which drops size arrows, logos and text around it.
        int objects = 0, bestObject = 0, bestCount = 0;
        for (int i = 0; i < px.Length; i++) {
            if (part[i] != 0) continue;
            part[i] = ++objects; queue.Enqueue(i); int mark = objects; int count = 1;
            fill(n => { count++; return true; }, mark);
            if (count > bestCount) { bestCount = count; bestObject = mark; }
        }
        int l = w, t = h, r = -1, d = -1;
        for (int i = 0; i < px.Length; i++) if (part[i] == bestObject) { int x = i % w, y = i / w; l = Math.Min(l, x); r = Math.Max(r, x); t = Math.Min(t, y); d = Math.Max(d, y); }
        int cw = r - l + 1, ch = d - t + 1; double shape = (double)cw / ch;
        if (bestCount < px.Length * 0.12 || shape < 0.95 || shape > 3.2) return null;

        // 3. A front view is symmetric and has a colorful screen. Backs are grey, angled views are lopsided.
        int same = 0; double color = 0; int colored = 0;
        for (int y = 0; y < ch; y++) for (int x = 0; x < cw; x++) {
            int i = (t + y) * w + l + x;
            if ((part[i] == bestObject) == (part[(t + y) * w + r - x] == bestObject)) same++;
            if (x > cw * 0.2 && x < cw * 0.8 && y > ch * 0.1 && y < ch * 0.55) {
                int c = px[i], hi = Math.Max((c >> 16) & 255, Math.Max((c >> 8) & 255, c & 255));
                color += hi == 0 ? 0 : (hi - low(c)) / (double)hi; colored++;
            }
        }
        double score = 3 * ((double)same / (cw * ch)) + 1.2 * Math.Min(1, color / Math.Max(1, colored) / 0.3) + 0.3 * cw / w;

        // 4. Transparent background with soft edges, cropped to the monitor.
        var cut = new int[cw * ch];
        for (int y = 0; y < ch; y++) for (int x = 0; x < cw; x++) {
            int i = (t + y) * w + l + x;
            if (part[i] != bestObject) continue;
            bool edge = x == 0 || y == 0 || x == cw - 1 || y == ch - 1 || part[i - 1] != bestObject || part[i + 1] != bestObject || part[i - w] != bestObject || part[i + w] != bestObject;
            int alpha = edge ? Math.Min(255, (255 - low(px[i])) * 2) : 255;
            cut[y * cw + x] = (alpha << 24) | (px[i] & 0xFFFFFF);
        }
        using (var b = new Bitmap(cw, ch, PixelFormat.Format32bppArgb)) using (var output = new MemoryStream()) {
            var bits = b.LockBits(new Rectangle(0, 0, cw, ch), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
            Marshal.Copy(cut, 0, bits.Scan0, cut.Length); b.UnlockBits(bits);
            b.Save(output, ImageFormat.Png);
            return new Candidate { Png = output.ToArray(), Score = score };
        }
    }
}

// Hidden window: global hotkeys, display changes, USB changes and sleep.
public class MessageWindow : NativeWindow {
    [DllImport("user32.dll", SetLastError = true)] static extern bool RegisterHotKey(IntPtr window, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr window, int id);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
    [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code, uint type);

    public int Pressed;                 // last hotkey (1 or 2), reset by the reader
    public DateTime DisplayChanged = DateTime.MinValue;
    public bool UsbChanged;
    public DateTime UsbPausedUntil = DateTime.MinValue;   // USB devices come and go around sleep, ignore that

    public MessageWindow() { CreateHandle(new CreateParams()); }
    public bool Register(int id) { return RegisterHotKey(Handle, id, 0x4003, (uint)('0' + id)); }   // Ctrl+Alt+<id>, no repeat
    public void Unregister(int id) { UnregisterHotKey(Handle, id); }

    protected override void WndProc(ref Message m) {
        if (m.Msg == 0x0312) {
            int id = m.WParam.ToInt32();
            if ((GetAsyncKeyState(0xA5) & 0x8000) != 0) {
                // Right Alt is AltGr, which Windows reports as Ctrl+Alt. On Canadian French AltGr+2 types @,
                // so give the key back to the active program instead of switching the monitors.
                byte key = (byte)('0' + id), scan = (byte)MapVirtualKey(key, 0);
                Unregister(id);
                keybd_event(key, scan, 0, IntPtr.Zero);
                keybd_event(key, scan, 2, IntPtr.Zero);
                Register(id);
            } else Pressed = id;
        }
        if (m.Msg == 0x007E) DisplayChanged = DateTime.Now;
        if (m.Msg == 0x0219) UsbChanged = true;
        if (m.Msg == 0x0218) {
            int power = m.WParam.ToInt32();
            if (power == 4) UsbPausedUntil = DateTime.MaxValue;
            if (power == 7 || power == 18) UsbPausedUntil = DateTime.Now.AddSeconds(10);
        }
        base.WndProc(ref m);
    }
}

// Name, icon and start command that the taskbar uses for this window, also when it is pinned.
public static class Taskbar {
    [StructLayout(LayoutKind.Sequential, Pack = 4)] struct PropertyKey { public Guid Format; public uint Id; }
    [StructLayout(LayoutKind.Explicit, Size = 24)] struct PropVariant { [FieldOffset(0)] public ushort Type; [FieldOffset(8)] public IntPtr Text; }
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPropertyStore { void GetCount(out uint count); void GetAt(uint index, out PropertyKey key); void GetValue(ref PropertyKey key, out PropVariant value); void SetValue(ref PropertyKey key, ref PropVariant value); void Commit(); }
    [DllImport("shell32.dll", PreserveSig = false)] static extern void SHGetPropertyStoreForWindow(IntPtr window, ref Guid id, out IPropertyStore store);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr window, int command);

    public static void Register(IntPtr window, string appId, string name, string icon, string command) {
        var iid = typeof(IPropertyStore).GUID; IPropertyStore store;
        SHGetPropertyStoreForWindow(window, ref iid, out store);
        Set(store, 2, command); Set(store, 3, icon); Set(store, 4, name); Set(store, 5, appId);   // the id goes last
        store.Commit(); Marshal.ReleaseComObject(store);
    }

    static void Set(IPropertyStore store, uint id, string text) {
        var key = new PropertyKey { Format = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), Id = id };
        var value = new PropVariant { Type = 31, Text = Marshal.StringToCoTaskMemUni(text) };
        try { store.SetValue(ref key, ref value); } finally { Marshal.FreeCoTaskMem(value.Text); }
    }

    // The launcher starts PowerShell hidden, and Windows applies that to the first window shown. The taskbar
    // then never hears about it. Use up that first call here, so the real one works.
    public static void ForgetHiddenStart(IntPtr window) { ShowWindow(window, 0); }
}

public static class Native {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern int SetCurrentProcessExplicitAppUserModelID(string id);
    [DllImport("dwmapi.dll")] public static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);
}
'@

$AppName = 'Monitor Input Switcher'

# --- One instance only: a second start just shows the first window -------------------------------
$createdNew = $false
$mutex = New-Object Threading.Mutex($true, 'Local\MonitorInputSwitcher', [ref]$createdNew)
$showSignal = New-Object Threading.EventWaitHandle($false, 'AutoReset', 'Local\MonitorInputSwitcherShow')
if (-not $createdNew) { [void]$showSignal.Set(); exit }

# Own identity, so the taskbar shows this app and its icon instead of PowerShell.
[void][Native]::SetCurrentProcessExplicitAppUserModelID('MonitorInputSwitcher')
if (-not [Native]::SetProcessDpiAwarenessContext([IntPtr](-4))) { [void][Native]::SetProcessDPIAware() }
[Windows.Forms.Application]::EnableVisualStyles()

# --- Settings ------------------------------------------------------------------------------------
$ConfigPath = Join-Path $PSScriptRoot 'MonitorSwitcher.json'
$InputNames = @{ 1 = 'VGA1'; 2 = 'VGA2'; 3 = 'DVI1'; 4 = 'DVI2'; 15 = 'DP1'; 16 = 'DP2'; 17 = 'HDMI1'; 18 = 'HDMI2'; 27 = 'USB-C' }
$config = [pscustomobject]@{ LaptopName = 'Laptop (DisplayPort)'; PcName = 'PC (HDMI)'; WebPhotos = $true; Monitors = @(); Computers = @() }

$live = @{}          # instance -> what the last scan found (missing = not reachable from this PC)
$seen = @{}          # instances found since the app started or since Refresh
$rowStatus = @{}     # instance -> @{ Text; Color }
$message = @{ Text = ''; Color = $null }
$hotkeyWarning = ''
$job = $null         # running background task
$busyText = ''
$busyTarget = $null  # "Laptop|" or "Laptop|<instance>" while switching
$showSettings = $false
$pending = $null     # switch asked by the USB switch, started as soon as no other work is running
$usbHere = $null     # are the USB switch's devices on this computer? ($null = not known yet)
$usbSince = $null    # when that seemed to change
$usbLearn = $null    # set while waiting for the user to press the USB switch
$models = @{}         # instance -> model name, used to find a photo
$rows = @{}; $editors = @(); $photoTried = @{}; $photoIndex = @{}; $photoJob = $null
$poll = $null        # quiet re-read of the inputs, see Update-Poll
$nextPoll = [DateTime]::MinValue
$scanned = $false    # the first scan is done

function Import-Config {
    if (-not (Test-Path -LiteralPath $ConfigPath)) { return }
    try {
        $saved = Get-Content -LiteralPath $ConfigPath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($saved.LaptopName) { $config.LaptopName = $saved.LaptopName }
        if ($saved.PcName) { $config.PcName = $saved.PcName }
        if ($null -ne $saved.WebPhotos) { $config.WebPhotos = [bool]$saved.WebPhotos }
        $config.Monitors = @($saved.Monitors | Where-Object { $_.Instance })
        $config.Computers = @($saved.Computers | Where-Object { $_.Name })
    } catch {
        Copy-Item -LiteralPath $ConfigPath "$ConfigPath.bad" -Force
        Set-Message 'The settings file was damaged. It was kept as MonitorSwitcher.json.bad and new settings were made.' $Red
    }
}

function Save-Config {
    try { $config | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $ConfigPath -Encoding UTF8 -ErrorAction Stop; $true }
    catch { Set-Message "Could not save the settings: $($_.Exception.Message)" $Red; $false }
}

# Only the monitors of this computer, so the folder can be copied or synced between computers.
function Get-Saved { @($config.Monitors | Where-Object { $_.Computer -eq $env:COMPUTERNAME }) }
# The ones in use now. Monitors saved at another desk stay in the file but are not shown.
function Get-Monitors { @(Get-Saved | Where-Object { $seen[$_.Instance] }) }

# Settings of this computer: which button it is, and the USB switch it follows.
function Get-Computer {
    $c = $config.Computers | Where-Object Name -eq $env:COMPUTERNAME | Select-Object -First 1
    if (-not $c) {
        $c = [pscustomobject]@{ Name = $env:COMPUTERNAME; ThisIs = $null; FollowUsb = $false; UsbIds = @() }
        $config.Computers = @($config.Computers) + $c
    }
    $c
}

# 'Laptop' or 'Pc'. Until it is chosen in Settings, it comes from the cable type.
function Get-ThisIs {
    $chosen = (Get-Computer).ThisIs
    if ($chosen) { $chosen } elseif (@($live.Values | Where-Object { $_.Connection -eq 'HDMI' }).Count) { 'Pc' } else { 'Laptop' }
}

function Get-InputName([int]$value) {
    if ($InputNames.ContainsKey($value)) { $InputNames[$value] } else { "Input $value" }
}

function Get-InputKind([int]$value) {
    if ($value -in 15, 16) { 'DisplayPort' } elseif ($value -in 17, 18) { 'HDMI' } else { '' }
}

# Reads the input list, e.g. "60(01 0F 11 )", from the capabilities string.
function Get-CapsInputs([string]$caps) {
    if ($caps -match '(?<![0-9A-Fa-f])60\s*\(([0-9A-Fa-f\s]+)\)') {
        @($Matches[1].Trim() -split '\s+' | ForEach-Object { [Convert]::ToInt32($_, 16) })
    }
}

# Picks the inputs for a monitor seen for the first time (or after Re-detect).
function New-MonitorConfig($found, $name, $connection, $serial) {
    $inputs = @(Get-CapsInputs $found.Caps)
    if (-not $inputs) { $inputs = @(15, 16, 17, 18) }
    if ($found.Current -gt 0 -and $found.Current -notin $inputs) { $inputs += $found.Current }
    $laptop = @($inputs | Where-Object { $_ -in 15, 16 }) + 15 | Select-Object -First 1
    $pc = @($inputs | Where-Object { $_ -in 17, 18 }) + 17 | Select-Object -First 1
    # The cable type Windows reports tells us which button is this computer. If the monitor is showing
    # us now, its current value is the right one, even if the monitor uses unusual numbers.
    if ($found.Current -gt 0 -and (Get-InputKind $found.Current) -in $connection, '') {
        if ($connection -eq 'DisplayPort') { $laptop = $found.Current }
        if ($connection -eq 'HDMI') { $pc = $found.Current }
    }
    [pscustomobject]@{
        Instance = $found.Instance; Computer = $env:COMPUTERNAME; Serial = $serial; Name = $name
        LaptopInput = $laptop; PcInput = $pc; Inputs = $inputs; CanReturn = $null
    }
}

# --- Background work -----------------------------------------------------------------------------
# DDC/CI is slow, so it runs in a task and the timer below picks up the result.
function Start-Work($task, $text, $done, $data) {
    $script:job = @{ Task = $task; Done = $done; Data = $data }
    $script:busyText = $text
    Update-Ui
}

function Start-Scan([switch]$Reset) {
    if ($script:job) { return }
    # Names and cable types come from WMI. 2147483648, 6, 11 and 13 are built-in laptop screens.
    $wmi = @{}; $internal = @()
    try {
        $ids = @(Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorID -ErrorAction Stop)
        foreach ($c in Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorConnectionParams -ErrorAction Stop) {
            if ($c.VideoOutputTechnology -in 2147483648, 6, 11, 13) { $internal += $c.InstanceName; continue }
            $id = $ids | Where-Object InstanceName -eq $c.InstanceName
            $wmi[$c.InstanceName] = @{
                Name = -join ($id.UserFriendlyName | Where-Object { $_ } | ForEach-Object { [char]$_ })
                Serial = ($c.InstanceName -split '\\')[1] + '/' + -join ($id.SerialNumberID | Where-Object { $_ } | ForEach-Object { [char]$_ })
                Connection = switch ($c.VideoOutputTechnology) { 5 { 'HDMI' } 10 { 'DisplayPort' } 4 { 'DVI' } 0 { 'VGA' } default { '' } }
            }
        }
    } catch { }
    $script:internal = [string[]]$internal
    $known = @(if (-not $Reset) { (Get-Saved).Instance })
    Start-Work ([Ddc]::Scan([string[]]$internal, [string[]]$known)) 'Detecting monitors...' {
        param($found, $data)
        if ($data.Reset) {
            $shown = @((Get-Monitors).Instance)
            $script:config.Monitors = @($config.Monitors | Where-Object { $_.Instance -notin $shown })
            $rowStatus.Clear()
        }
        $before = @{}; foreach ($id in $live.Keys) { $before[$id] = $live[$id].Current }
        $live.Clear()
        $changed = [bool]$data.Reset
        foreach ($f in $found) {
            $w = $data.Wmi[$f.Instance]
            $connection = if ($w) { $w.Connection } else { '' }
            $live[$f.Instance] = @{ Current = $f.Current; Error = $f.Error; Connection = $connection; X = $f.X }
            if ($w.Name) { $models[$f.Instance] = $w.Name }
            $seen[$f.Instance] = $true
            if ((Get-Saved).Instance -contains $f.Instance) { continue }
            # Windows gives a monitor a new id when it moves between the dock and a direct cable. Same model
            # and serial number = same monitor, so keep its settings and only redo the return test.
            $moved = Get-Saved | Where-Object { $w -and $_.Serial -eq $w.Serial -and $_.Instance -notin $found.Instance } | Select-Object -First 1
            if ($moved) { $moved.Instance = $f.Instance; $moved.CanReturn = $null; $changed = $true; continue }
            if ($f.Error) { continue }      # not saved until DDC/CI works, so its inputs are read properly then
            $name = if ($w -and $w.Name) { $w.Name } else { $f.Description }
            $same = @(Get-Monitors | Where-Object { $_.Name -eq $name -or $_.Name -like "$name #*" }).Count
            if ($same) { $name = "$name #$($same + 1)" }
            $script:config.Monitors = @($config.Monitors) + (New-MonitorConfig $f $name $connection $(if ($w) { $w.Serial }))
            $changed = $true
        }
        if ($changed) { [void](Save-Config) }
        $bad = @($found | Where-Object Error).Count
        if (-not $found) { Set-Message "This computer sees no external monitor. If one is showing another computer, use the monitor's own button." $Red }
        elseif ($bad) { Set-Message "$bad monitor(s) do not answer. Check that DDC/CI is enabled in the monitor's own menu." $Red }
        elseif ($data.Reset) { Set-Message 'Monitors detected and settings refreshed.' $Green }
        if ($scanned -and -not $data.Reset) { Show-HandsOff $before }
        $script:scanned = $true
    } @{ Reset = $Reset; Wmi = $wmi }
}

# $target is 'Laptop' or 'Pc'. Without $instance, all monitors of this computer are switched.
function Start-Switch([string]$target, [string]$instance, [string]$reason) {
    if ($script:job) { return }
    $monitors = @(Get-Monitors | Where-Object { -not $instance -or $_.Instance -eq $instance })
    if (-not $monitors) { Set-Message 'No monitor to switch. Open Settings and choose Re-detect.' $Red; Update-Ui; return }
    $values = @($monitors | ForEach-Object { [int]$_."${target}Input" })
    $label = if ($target -eq 'Laptop') { $config.LaptopName } else { $config.PcName }
    $script:busyTarget = "$target|$instance"
    Start-Work ([Ddc]::Switch([string[]]$monitors.Instance, [int[]]$values, $DryRun)) "${reason}Switching to $label..." {
        param($results, $data)
        $ok = 0
        foreach ($r in $results) {
            $to = Get-InputName $r.Value
            $text = ''; $color = $Red
            if (-not $r.Found) { $text = "Failed: not reachable from this computer. Use the monitor's own button." }
            elseif (-not $r.Sent) { $text = "Failed ($($r.Error)). Check that DDC/CI is enabled in the monitor's menu." }
            elseif ($r.ReadBack -eq $r.Value) { $text = "Switched to $to"; $color = $Green; $ok++ }
            elseif ($r.ReadBack -lt 0) { $text = "Command sent for $to, but the monitor did not confirm it"; $color = $Amber; $ok++ }
            else { $text = "Failed: the monitor ignored the command and is on $(Get-InputName $r.ReadBack)" }
            if ($DryRun) { $text += ' (dry run, nothing sent)' }
            $rowStatus[$r.Instance] = @{ Text = $text; Color = $color }
            if ($r.Sent -and $live[$r.Instance] -and -not $DryRun) { $live[$r.Instance].Current = if ($r.ReadBack -ge 0) { $r.ReadBack } else { $r.Value } }
        }
        $total = @($results).Count
        Set-Message "$($data): $ok of $total monitor(s) OK" $(if ($ok -eq $total) { $Green } else { $Red })
        Show-Balloon
    } "$reason$label"
}

function Start-ReturnTest([string]$instance) {
    if ($script:job) { return }
    $m = Get-Monitors | Where-Object Instance -eq $instance
    $now = if ($live[$instance]) { $live[$instance].Current } else { -1 }
    if ($now -notin $m.LaptopInput, $m.PcInput -or $m.LaptopInput -eq $m.PcInput) {
        Set-Message 'The test needs the monitor to be showing this computer on one of its two saved inputs.' $Red; Update-Ui; return
    }
    $away = if ($now -eq $m.LaptopInput) { $m.PcInput } else { $m.LaptopInput }
    $text = "This switches $($m.Name) from $(Get-InputName $now) to $(Get-InputName $away) for about 8 seconds, then tries to bring it back.`n`n" +
        "The screen may go black. If it does not come back within 30 seconds, use the button or joystick on the monitor itself: " +
        "open Input Source and choose $(Get-InputName $now).`n`nStart the test?"
    if ([Windows.MessageBox]::Show($win, $text, 'Test return', 'OKCancel', 'Warning', 'Cancel') -ne 'OK') { return }
    Start-Work ([Ddc]::TestReturn($instance, $away, $now, $DryRun)) "Testing $($m.Name)... wait about 20 seconds" {
        param($result, $m)
        if ($result[0] -eq '?') { $rowStatus[$m.Instance] = @{ Text = "Test proved nothing: $($result.Substring(1))"; Color = $Amber }; return }
        $m.CanReturn = $result
        [void](Save-Config)
        if ($result -eq 'yes') { $rowStatus[$m.Instance] = @{ Text = 'Test passed: this computer can bring the monitor back'; Color = $Green } }
        else { $rowStatus[$m.Instance] = @{ Text = "Test failed: use the monitor's own button to come back"; Color = $Red } }
    } $m
}

# --- Hands-off detection -------------------------------------------------------------------------
# The apps on the two computers never talk to each other. Each one notices that the monitors, or the
# USB switch, moved without its own command: someone switched from the other computer or by hand.
function Show-Balloon { if (-not $win.IsVisible) { $tray.ShowBalloonTip(3000, $AppName, $message.Text, 'None') } }

# $before = instance -> input at the previous look. Compares it with $live.
function Show-HandsOff($before) {
    $mine = "$(Get-ThisIs)Input"; $left = @(); $came = @()
    foreach ($m in Get-Monitors) {
        $old = $before[$m.Instance]; $new = if ($live[$m.Instance]) { $live[$m.Instance].Current }
        if ($old -eq -1 -or $new -eq -1) { continue }        # could not be read, proves nothing
        if ($old -eq $m.$mine -and $new -ne $m.$mine) { $left += $m.Name; $rowStatus.Remove($m.Instance) }
        if ($new -eq $m.$mine -and $old -ne $m.$mine) { $came += $m.Name; $rowStatus.Remove($m.Instance) }
    }
    $parts = @(if ($left) { "$($left -join ' and ') left this computer" }; if ($came) { "$($came -join ' and ') now on this computer" })
    if ($parts) { Set-Message "Hands-off detected: $($parts -join ', ')." $Green; Show-Balloon }
}

# Every 5 seconds, quietly reads the inputs again. This only reads, it never switches anything.
function Update-Poll {
    if ($poll) {
        if (-not $poll.IsCompleted) { return }
        $p = $poll; $script:poll = $null; $script:nextPoll = [DateTime]::Now.AddSeconds(5)
        if ($job -or $p.IsFaulted) { return }                # a switch started meanwhile: this is outdated
        $before = @{}; $changed = $false
        foreach ($id in $live.Keys) { $before[$id] = $live[$id].Current }
        foreach ($f in $p.Result) {
            if ($f.Current -lt 0 -or -not $live[$f.Instance] -or $live[$f.Instance].Current -eq $f.Current) { continue }
            $live[$f.Instance].Current = $f.Current; $live[$f.Instance].Error = ''; $changed = $true
        }
        if ($changed) { Show-HandsOff $before; Update-Ui }
    } elseif ($scanned -and $live.Count -and -not $job -and [DateTime]::Now -gt $nextPoll) {
        $script:poll = [Ddc]::Scan($internal, [string[]]$live.Keys)
    }
}

# --- USB switch ----------------------------------------------------------------------------------
# A USB switch has no special signal: its devices just leave one computer and appear on the other.
# When they leave, switch to the other computer (this one is still the active input, so the monitors
# listen). When they arrive, switch to this computer.
function Get-UsbIds { [Usb]::Present() }

# $on = the checkbox. Turning it on the first time, or -Again, asks for a press to learn the devices.
function Set-FollowUsb([bool]$on, [switch]$Again) {
    if (-not (Save-Settings -KeepOpen)) { Update-Ui; return }
    $c = Get-Computer
    $script:usbLearn = $null; $script:usbHere = $null; $script:usbSince = $null
    $c.FollowUsb = $on -and [bool]$c.UsbIds
    if ($on -and ($Again -or -not $c.UsbIds)) {
        $script:usbLearn = @{ Before = @(Get-UsbIds); Started = [DateTime]::Now; Changed = $null }
        Set-Message 'Press the button on your USB switch now...' $Amber
    } elseif ($on) { Set-Message 'The monitors now follow the USB switch.' $Green }
    else { Set-Message 'The monitors no longer follow the USB switch.' $Green }
    [void](Save-Config)
    Update-Ui
}
function Update-Usb {
    $now = [DateTime]::Now
    if ($usbLearn) {
        $ids = @(Get-UsbIds)
        $moved = @($usbLearn.Before | Where-Object { $_ -notin $ids })
        if (-not $moved) { $moved = @($ids | Where-Object { $_ -notin $usbLearn.Before }) }
        if ($moved -and -not $usbLearn.Changed) { $usbLearn.Changed = $now }
        if ($moved -and ($now - $usbLearn.Changed).TotalSeconds -gt 2.5) {
            $c = Get-Computer; $c.UsbIds = $moved; $c.FollowUsb = $true
            $script:usbLearn = $null; $script:usbHere = $null; $script:usbSince = $null
            if (Save-Config) { Set-Message "USB switch found ($($moved.Count) device(s)). The monitors now follow it." $Green }
            Update-Ui
        } elseif (-not $moved -and ($now - $usbLearn.Started).TotalSeconds -gt 30) {
            $script:usbLearn = $null
            Set-Message 'No USB change seen in 30 seconds. Is the USB switch connected to this computer?' $Red
            Update-Ui
        }
        return
    }
    $c = Get-Computer
    if (-not $c.UsbIds) { return }
    $saved = @($c.UsbIds)
    if ($now -lt $window.UsbPausedUntil) { $script:usbHere = $null; $script:usbSince = $null; return }
    if ($null -ne $usbHere -and -not $window.UsbChanged -and -not $usbSince) { return }
    $window.UsbChanged = $false
    $ids = Get-UsbIds
    if ($null -eq $ids) { return }
    $here = [bool]@($saved | Where-Object { $_ -in $ids }).Count
    if ($null -eq $usbHere) { $script:usbHere = $here; return }      # just started or woke up: only look
    if ($here -eq $usbHere) { $script:usbSince = $null; return }
    if (-not $usbSince) { $script:usbSince = $now; return }
    if (($now - $usbSince).TotalSeconds -lt 0.8) { return }          # ignore short USB hiccups
    $script:usbHere = $here; $script:usbSince = $null
    $this = Get-ThisIs
    if ($c.FollowUsb) { $script:pending = if ($here) { $this } elseif ($this -eq 'Laptop') { 'Pc' } else { 'Laptop' } }
    else { Set-Message "Hands-off detected: the USB switch $(if ($here) { 'came to' } else { 'left' }) this computer." $Green; Show-Balloon; Update-Ui }
}

# --- Window --------------------------------------------------------------------------------------
$Muted = '#A6ACBD'; $Green = '#6FD39A'; $Red = '#FF8A84'; $Amber = '#F2C063'
$Accent = @{ Laptop = '#4CA3FF'; Pc = '#B77BFF' }          # one color per computer, used everywhere
$brushes = New-Object Windows.Media.BrushConverter

# Tooltips open fast and stay. These settings are not inherited from the window, so change the defaults.
foreach ($d in @('InitialShowDelay', 120), @('BetweenShowDelay', 0), @('ShowDuration', 60000)) {
    [Windows.Controls.ToolTipService]::"$($d[0])Property".OverrideMetadata([Windows.FrameworkElement], (New-Object Windows.FrameworkPropertyMetadata $d[1]))
}

$win = [Windows.Markup.XamlReader]::Parse(@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Width="680" SizeToContent="Height" ResizeMode="CanMinimize" WindowStartupLocation="CenterScreen"
        Background="#0F1118" Foreground="#ECEEF2" FontFamily="Segoe UI Variable Text, Segoe UI" FontSize="13"
        UseLayoutRounding="True" TextOptions.TextFormattingMode="Display">
  <Window.Resources>
    <LinearGradientBrush x:Key="LaptopFill" StartPoint="0,0" EndPoint="1,1"><GradientStop Color="#2B8CFF" Offset="0"/><GradientStop Color="#3B5BDB" Offset="1"/></LinearGradientBrush>
    <LinearGradientBrush x:Key="PcFill" StartPoint="0,0" EndPoint="1,1"><GradientStop Color="#9A5BFF" Offset="0"/><GradientStop Color="#C0408F" Offset="1"/></LinearGradientBrush>
    <Style x:Key="Muted" TargetType="TextBlock"><Setter Property="Foreground" Value="#A6ACBD"/><Setter Property="TextWrapping" Value="Wrap"/></Style>

    <Style TargetType="ToolTip">
      <Setter Property="Placement" Value="Bottom"/><Setter Property="VerticalOffset" Value="6"/>
      <Setter Property="Foreground" Value="#ECEEF2"/><Setter Property="FontSize" Value="13"/><Setter Property="FontFamily" Value="Segoe UI Variable Text, Segoe UI"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ToolTip">
        <Border Background="#262B3B" BorderBrush="#3F475E" BorderThickness="1" CornerRadius="10" Padding="14,10" MaxWidth="340">
          <ContentPresenter><ContentPresenter.Resources><Style TargetType="TextBlock"><Setter Property="TextWrapping" Value="Wrap"/></Style></ContentPresenter.Resources></ContentPresenter>
        </Border>
      </ControlTemplate></Setter.Value></Setter>
      <Style.Triggers><EventTrigger RoutedEvent="ToolTip.Opened"><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetProperty="Opacity" From="0" To="1" Duration="0:0:0.12"/></Storyboard></BeginStoryboard></EventTrigger></Style.Triggers>
    </Style>

    <!-- The round "i": details appear when the mouse is over it -->
    <Style x:Key="Info" TargetType="ContentControl">
      <Setter Property="Foreground" Value="#8E96AB"/><Setter Property="Cursor" Value="Help"/><Setter Property="Focusable" Value="False"/>
      <Setter Property="VerticalAlignment" Value="Center"/><Setter Property="Margin" Value="7,0,0,0"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ContentControl">
        <Grid Width="18" Height="18" Background="Transparent">
          <Ellipse x:Name="Fill" Fill="#4CA3FF" Opacity="0"/><Ellipse Stroke="{TemplateBinding Foreground}" StrokeThickness="1.3"/>
          <TextBlock Text="i" FontWeight="Bold" FontSize="11" Foreground="{TemplateBinding Foreground}" HorizontalAlignment="Center" VerticalAlignment="Center"/>
        </Grid>
        <ControlTemplate.Triggers><Trigger Property="IsMouseOver" Value="True">
          <Setter Property="Foreground" Value="White"/>
          <Trigger.EnterActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Fill" Storyboard.TargetProperty="Opacity" To="0.9" Duration="0:0:0.15"/></Storyboard></BeginStoryboard></Trigger.EnterActions>
          <Trigger.ExitActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Fill" Storyboard.TargetProperty="Opacity" To="0" Duration="0:0:0.25"/></Storyboard></BeginStoryboard></Trigger.ExitActions>
        </Trigger></ControlTemplate.Triggers>
      </ControlTemplate></Setter.Value></Setter>
    </Style>

    <!-- Round icon button in the header -->
    <Style x:Key="Icon" TargetType="Button">
      <Setter Property="Foreground" Value="#C6CBD8"/><Setter Property="Cursor" Value="Hand"/><Setter Property="FocusVisualStyle" Value="{x:Null}"/>
      <Setter Property="FontFamily" Value="Segoe Fluent Icons, Segoe MDL2 Assets"/><Setter Property="FontSize" Value="16"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="Button">
        <Grid Width="38" Height="38"><Border x:Name="Hover" CornerRadius="19" Background="White" Opacity="0.05"/><Border x:Name="Focus" CornerRadius="19" BorderThickness="2" BorderBrush="Transparent"/>
          <ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/></Grid>
        <ControlTemplate.Triggers>
          <Trigger Property="IsMouseOver" Value="True">
            <Trigger.EnterActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Hover" Storyboard.TargetProperty="Opacity" To="0.16" Duration="0:0:0.12"/></Storyboard></BeginStoryboard></Trigger.EnterActions>
            <Trigger.ExitActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Hover" Storyboard.TargetProperty="Opacity" To="0.05" Duration="0:0:0.25"/></Storyboard></BeginStoryboard></Trigger.ExitActions>
          </Trigger>
          <Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="Focus" Property="BorderBrush" Value="#8FB4FF"/></Trigger>
        </ControlTemplate.Triggers>
      </ControlTemplate></Setter.Value></Setter>
    </Style>

    <!-- Normal button. BorderBrush = its color. Tag: On = active, Busy = switching to it now -->
    <Style TargetType="Button">
      <Setter Property="Foreground" Value="#ECEEF2"/><Setter Property="Cursor" Value="Hand"/><Setter Property="BorderBrush" Value="{StaticResource LaptopFill}"/>
      <Setter Property="Padding" Value="14,8"/><Setter Property="FocusVisualStyle" Value="{x:Null}"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="Button">
        <Grid x:Name="Root" RenderTransformOrigin="0.5,0.5"><Grid.RenderTransform><ScaleTransform/></Grid.RenderTransform>
          <Border CornerRadius="14" Background="#1E2230" BorderBrush="#2E3446" BorderThickness="1"/>
          <Border x:Name="Active" CornerRadius="14" Opacity="0" Background="{TemplateBinding BorderBrush}"/>
          <Border x:Name="Pulse" CornerRadius="14" Opacity="0" Background="{TemplateBinding BorderBrush}"/>
          <Border x:Name="Hover" CornerRadius="14" Opacity="0" Background="White"/>
          <Border x:Name="Focus" CornerRadius="14" BorderThickness="2" BorderBrush="Transparent"/>
          <ContentPresenter Margin="{TemplateBinding Padding}" HorizontalAlignment="Center" VerticalAlignment="Center"/>
        </Grid>
        <ControlTemplate.Triggers>
          <Trigger Property="Tag" Value="On">
            <Trigger.EnterActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Active" Storyboard.TargetProperty="Opacity" To="1" Duration="0:0:0.35"/></Storyboard></BeginStoryboard></Trigger.EnterActions>
            <Trigger.ExitActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Active" Storyboard.TargetProperty="Opacity" To="0" Duration="0:0:0.35"/></Storyboard></BeginStoryboard></Trigger.ExitActions>
          </Trigger>
          <Trigger Property="Tag" Value="Busy">
            <Trigger.EnterActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Pulse" Storyboard.TargetProperty="Opacity" From="0.15" To="0.8" Duration="0:0:0.5" AutoReverse="True" RepeatBehavior="Forever"/></Storyboard></BeginStoryboard></Trigger.EnterActions>
            <Trigger.ExitActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Pulse" Storyboard.TargetProperty="Opacity" To="0" Duration="0:0:0.3"/></Storyboard></BeginStoryboard></Trigger.ExitActions>
          </Trigger>
          <Trigger Property="IsMouseOver" Value="True">
            <Trigger.EnterActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Hover" Storyboard.TargetProperty="Opacity" To="0.09" Duration="0:0:0.12"/></Storyboard></BeginStoryboard></Trigger.EnterActions>
            <Trigger.ExitActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Hover" Storyboard.TargetProperty="Opacity" To="0" Duration="0:0:0.25"/></Storyboard></BeginStoryboard></Trigger.ExitActions>
          </Trigger>
          <Trigger Property="IsPressed" Value="True">
            <Trigger.EnterActions><BeginStoryboard><Storyboard>
              <DoubleAnimation Storyboard.TargetName="Root" Storyboard.TargetProperty="(UIElement.RenderTransform).(ScaleTransform.ScaleX)" To="0.97" Duration="0:0:0.08"/>
              <DoubleAnimation Storyboard.TargetName="Root" Storyboard.TargetProperty="(UIElement.RenderTransform).(ScaleTransform.ScaleY)" To="0.97" Duration="0:0:0.08"/></Storyboard></BeginStoryboard></Trigger.EnterActions>
            <Trigger.ExitActions><BeginStoryboard><Storyboard>
              <DoubleAnimation Storyboard.TargetName="Root" Storyboard.TargetProperty="(UIElement.RenderTransform).(ScaleTransform.ScaleX)" To="1" Duration="0:0:0.12"/>
              <DoubleAnimation Storyboard.TargetName="Root" Storyboard.TargetProperty="(UIElement.RenderTransform).(ScaleTransform.ScaleY)" To="1" Duration="0:0:0.12"/></Storyboard></BeginStoryboard></Trigger.ExitActions>
          </Trigger>
          <Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="Focus" Property="BorderBrush" Value="#8FB4FF"/></Trigger>
        </ControlTemplate.Triggers>
      </ControlTemplate></Setter.Value></Setter>
    </Style>

    <!-- Monitor picture: grows a little under the mouse and shows what a click does -->
    <Style x:Key="Tile" TargetType="Button">
      <Setter Property="Cursor" Value="Hand"/><Setter Property="FocusVisualStyle" Value="{x:Null}"/><Setter Property="Foreground" Value="White"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="Button">
        <Grid Background="Transparent">
          <Grid x:Name="Root" RenderTransformOrigin="0.5,0.7"><Grid.RenderTransform><ScaleTransform/></Grid.RenderTransform><ContentPresenter/></Grid>
          <Border x:Name="Hint" Opacity="0" IsHitTestVisible="False" CornerRadius="15" Background="#E6141824" BorderBrush="#59FFFFFF" BorderThickness="1" Padding="14,6" HorizontalAlignment="Center" VerticalAlignment="Center">
            <TextBlock Text="{TemplateBinding Tag}" FontWeight="SemiBold" TextWrapping="Wrap" TextAlignment="Center"/></Border>
          <Border x:Name="Focus" CornerRadius="14" BorderThickness="2" BorderBrush="Transparent"/>
        </Grid>
        <ControlTemplate.Triggers>
          <Trigger Property="IsMouseOver" Value="True">
            <Trigger.EnterActions><BeginStoryboard><Storyboard>
              <DoubleAnimation Storyboard.TargetName="Hint" Storyboard.TargetProperty="Opacity" To="1" Duration="0:0:0.15"/>
              <DoubleAnimation Storyboard.TargetName="Root" Storyboard.TargetProperty="(UIElement.RenderTransform).(ScaleTransform.ScaleX)" To="1.04" Duration="0:0:0.2"/>
              <DoubleAnimation Storyboard.TargetName="Root" Storyboard.TargetProperty="(UIElement.RenderTransform).(ScaleTransform.ScaleY)" To="1.04" Duration="0:0:0.2"/></Storyboard></BeginStoryboard></Trigger.EnterActions>
            <Trigger.ExitActions><BeginStoryboard><Storyboard>
              <DoubleAnimation Storyboard.TargetName="Hint" Storyboard.TargetProperty="Opacity" To="0" Duration="0:0:0.2"/>
              <DoubleAnimation Storyboard.TargetName="Root" Storyboard.TargetProperty="(UIElement.RenderTransform).(ScaleTransform.ScaleX)" To="1" Duration="0:0:0.25"/>
              <DoubleAnimation Storyboard.TargetName="Root" Storyboard.TargetProperty="(UIElement.RenderTransform).(ScaleTransform.ScaleY)" To="1" Duration="0:0:0.25"/></Storyboard></BeginStoryboard></Trigger.ExitActions>
          </Trigger>
          <Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="Focus" Property="BorderBrush" Value="#8FB4FF"/><Setter TargetName="Hint" Property="Opacity" Value="1"/></Trigger>
        </ControlTemplate.Triggers>
      </ControlTemplate></Setter.Value></Setter>
    </Style>

    <Style TargetType="TextBox">
      <Setter Property="Foreground" Value="#ECEEF2"/><Setter Property="CaretBrush" Value="#ECEEF2"/><Setter Property="Padding" Value="8,6"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="TextBox">
        <Border x:Name="Box" CornerRadius="8" Background="#2D313C" BorderBrush="#3C4250" BorderThickness="1">
          <ScrollViewer x:Name="PART_ContentHost"/></Border>
        <ControlTemplate.Triggers><Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="Box" Property="BorderBrush" Value="#5B93FF"/></Trigger></ControlTemplate.Triggers>
      </ControlTemplate></Setter.Value></Setter>
    </Style>

    <Style TargetType="ComboBoxItem">
      <Setter Property="Foreground" Value="#ECEEF2"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ComboBoxItem">
        <Border x:Name="Box" CornerRadius="6" Padding="8,6" Background="Transparent"><ContentPresenter/></Border>
        <ControlTemplate.Triggers><Trigger Property="IsHighlighted" Value="True"><Setter TargetName="Box" Property="Background" Value="#2F5FC4"/></Trigger></ControlTemplate.Triggers>
      </ControlTemplate></Setter.Value></Setter>
    </Style>
    <Style TargetType="ComboBox">
      <Setter Property="Foreground" Value="#ECEEF2"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ComboBox">
        <Grid>
          <ToggleButton Focusable="False" ClickMode="Press" IsChecked="{Binding IsDropDownOpen, Mode=TwoWay, RelativeSource={RelativeSource TemplatedParent}}">
            <ToggleButton.Template><ControlTemplate TargetType="ToggleButton">
              <Border x:Name="Box" CornerRadius="8" Background="#2D313C" BorderBrush="#3C4250" BorderThickness="1">
                <Path Data="M0,0 L4,4 L8,0" Stroke="#A3A9B8" StrokeThickness="1.5" HorizontalAlignment="Right" VerticalAlignment="Center" Margin="0,0,10,0"/></Border>
              <ControlTemplate.Triggers><Trigger Property="IsMouseOver" Value="True"><Setter TargetName="Box" Property="BorderBrush" Value="#5B93FF"/></Trigger></ControlTemplate.Triggers>
            </ControlTemplate></ToggleButton.Template>
          </ToggleButton>
          <TextBlock x:Name="Shown" Text="{Binding SelectionBoxItem, RelativeSource={RelativeSource TemplatedParent}}" TextTrimming="CharacterEllipsis" IsHitTestVisible="False" Margin="9,7,26,7"/>
          <TextBox x:Name="PART_EditableTextBox" Visibility="Collapsed" Padding="0" Margin="2,1,24,1" Foreground="#ECEEF2" CaretBrush="#ECEEF2">
            <TextBox.Template><ControlTemplate TargetType="TextBox"><ScrollViewer x:Name="PART_ContentHost" Margin="6,6,0,6" Background="Transparent"/></ControlTemplate></TextBox.Template>
          </TextBox>
          <Popup x:Name="PART_Popup" AllowsTransparency="True" PopupAnimation="Fade" Placement="Bottom" IsOpen="{TemplateBinding IsDropDownOpen}">
            <Border Background="#262A34" BorderBrush="#3C4250" BorderThickness="1" CornerRadius="8" Padding="4" Margin="0,4,0,0" MinWidth="{TemplateBinding ActualWidth}"><ItemsPresenter/></Border></Popup>
        </Grid>
        <ControlTemplate.Triggers><Trigger Property="IsEditable" Value="True">
          <Setter TargetName="PART_EditableTextBox" Property="Visibility" Value="Visible"/><Setter TargetName="Shown" Property="Visibility" Value="Collapsed"/></Trigger></ControlTemplate.Triggers>
      </ControlTemplate></Setter.Value></Setter>
    </Style>

    <Style TargetType="ScrollBar">
      <Setter Property="Width" Value="8"/><Setter Property="MinWidth" Value="8"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="ScrollBar">
        <Track x:Name="PART_Track" IsDirectionReversed="True"><Track.Thumb><Thumb><Thumb.Template><ControlTemplate TargetType="Thumb">
          <Border CornerRadius="3" Background="#4A5162" Margin="0,2,2,2"/></ControlTemplate></Thumb.Template></Thumb></Track.Thumb></Track>
      </ControlTemplate></Setter.Value></Setter>
    </Style>
    <Style TargetType="CheckBox">
      <Setter Property="Foreground" Value="#ECEEF2"/><Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template"><Setter.Value><ControlTemplate TargetType="CheckBox">
        <DockPanel Background="Transparent">
          <Grid Width="40" Height="22" Margin="0,0,10,0" VerticalAlignment="Center">
            <Border x:Name="Track" CornerRadius="11" Background="#3C4250"/>
            <Border x:Name="TrackOn" CornerRadius="11" Background="#3B7BF0" Opacity="0"/>
            <Ellipse x:Name="Knob" Width="16" Height="16" Fill="White" HorizontalAlignment="Left" Margin="3,0,0,0"/>
          </Grid>
          <ContentPresenter VerticalAlignment="Center"/>
        </DockPanel>
        <ControlTemplate.Triggers><Trigger Property="IsChecked" Value="True">
          <Trigger.EnterActions><BeginStoryboard><Storyboard>
            <DoubleAnimation Storyboard.TargetName="TrackOn" Storyboard.TargetProperty="Opacity" To="1" Duration="0:0:0.18"/>
            <ThicknessAnimation Storyboard.TargetName="Knob" Storyboard.TargetProperty="Margin" To="21,0,0,0" Duration="0:0:0.18"/></Storyboard></BeginStoryboard></Trigger.EnterActions>
          <Trigger.ExitActions><BeginStoryboard><Storyboard>
            <DoubleAnimation Storyboard.TargetName="TrackOn" Storyboard.TargetProperty="Opacity" To="0" Duration="0:0:0.18"/>
            <ThicknessAnimation Storyboard.TargetName="Knob" Storyboard.TargetProperty="Margin" To="3,0,0,0" Duration="0:0:0.18"/></Storyboard></BeginStoryboard></Trigger.ExitActions>
        </Trigger></ControlTemplate.Triggers>
      </ControlTemplate></Setter.Value></Setter>
    </Style>
  </Window.Resources>

  <Grid x:Name="Main">
    <!-- Soft light in the color of the active computer -->
    <Rectangle x:Name="AuraLaptop" Opacity="0"><Rectangle.Fill><RadialGradientBrush Center="0.2,0.95" GradientOrigin="0.2,0.95" RadiusX="0.75" RadiusY="0.8"><GradientStop Color="#552B8CFF" Offset="0"/><GradientStop Color="#002B8CFF" Offset="1"/></RadialGradientBrush></Rectangle.Fill></Rectangle>
    <Rectangle x:Name="AuraPc" Opacity="0"><Rectangle.Fill><RadialGradientBrush Center="0.8,0.95" GradientOrigin="0.8,0.95" RadiusX="0.75" RadiusY="0.8"><GradientStop Color="#559A5BFF" Offset="0"/><GradientStop Color="#009A5BFF" Offset="1"/></RadialGradientBrush></Rectangle.Fill></Rectangle>

    <DockPanel Margin="20,12,20,20">
      <DockPanel DockPanel.Dock="Top" Margin="0,0,0,6">
        <Button x:Name="ToggleSettings" DockPanel.Dock="Right" Style="{StaticResource Icon}" Margin="8,0,0,0"/>
        <Button x:Name="Refresh" DockPanel.Dock="Right" Style="{StaticResource Icon}" Content="&#xE72C;" ToolTip="Look for the monitors again"/>
        <ContentControl x:Name="Warning" DockPanel.Dock="Right" Style="{StaticResource Info}" Foreground="#F2C063" Margin="8,0" Visibility="Collapsed"/>
        <Ellipse x:Name="StatusDot" Width="9" Height="9" Margin="2,0,11,0" VerticalAlignment="Center"/>
        <TextBlock x:Name="Status" TextWrapping="Wrap" VerticalAlignment="Center" FontSize="14"/>
      </DockPanel>
      <ProgressBar x:Name="Progress" DockPanel.Dock="Top" IsIndeterminate="True" Height="2" BorderThickness="0" Background="Transparent" Foreground="#4CA3FF" Visibility="Hidden"/>

      <Grid>
        <Grid x:Name="Desk"><Grid.RowDefinitions><RowDefinition Height="Auto"/><RowDefinition Height="84"/><RowDefinition Height="Auto"/></Grid.RowDefinitions>
          <Canvas x:Name="Cables" Grid.RowSpan="3" IsHitTestVisible="False"/>
          <UniformGrid x:Name="Rows" Rows="1" Margin="0,8,0,0"/>
          <UniformGrid Grid.Row="2" Columns="2" Margin="-8,0">
            <Button x:Name="BigLaptop" Uid="Laptop|" Margin="8,0" MinHeight="96" Padding="16,14" BorderBrush="{StaticResource LaptopFill}"><DockPanel>
              <TextBlock Text="&#xE7F8;" FontFamily="Segoe Fluent Icons, Segoe MDL2 Assets" FontSize="36" VerticalAlignment="Center" Margin="0,0,16,0"/>
              <StackPanel VerticalAlignment="Center"><TextBlock x:Name="BigLaptopText" FontSize="16" FontWeight="SemiBold" TextWrapping="Wrap"/><TextBlock x:Name="BigLaptopNote" Opacity="0.8" Margin="0,3,0,0" TextWrapping="Wrap"/></StackPanel></DockPanel></Button>
            <Button x:Name="BigPc" Uid="Pc|" Margin="8,0" MinHeight="96" Padding="16,14" BorderBrush="{StaticResource PcFill}"><DockPanel>
              <TextBlock Text="&#xE977;" FontFamily="Segoe Fluent Icons, Segoe MDL2 Assets" FontSize="36" VerticalAlignment="Center" Margin="0,0,16,0"/>
              <StackPanel VerticalAlignment="Center"><TextBlock x:Name="BigPcText" FontSize="16" FontWeight="SemiBold" TextWrapping="Wrap"/><TextBlock x:Name="BigPcNote" Opacity="0.8" Margin="0,3,0,0" TextWrapping="Wrap"/></StackPanel></DockPanel></Button>
          </UniformGrid>
        </Grid>

        <ScrollViewer x:Name="Settings" VerticalScrollBarVisibility="Auto" Focusable="False" Visibility="Collapsed"><StackPanel Margin="0,8,0,0">
          <TextBlock Style="{StaticResource Muted}" Text="Computers" Margin="0,0,0,8"/>
          <UniformGrid Columns="2" Margin="-5,0,-5,18"><TextBox x:Name="EditLaptop" ToolTip="Name of the left computer" Margin="5,0"/><TextBox x:Name="EditPc" ToolTip="Name of the right computer" Margin="5,0"/></UniformGrid>
          <StackPanel Orientation="Horizontal" HorizontalAlignment="Left" Background="Transparent" Margin="0,0,0,8" ToolTip="Click a picture to try another photo. Test checks if this computer can bring that monitor back after switching away."><TextBlock Style="{StaticResource Muted}" Text="Monitors and their input for each computer"/>
            <ContentControl Style="{StaticResource Info}"/></StackPanel>
          <StackPanel x:Name="EditRows" Margin="0,0,0,10"/>
          <Grid Margin="0,0,0,16"><Grid.ColumnDefinitions><ColumnDefinition Width="Auto"/><ColumnDefinition/></Grid.ColumnDefinitions>
            <StackPanel Orientation="Horizontal" HorizontalAlignment="Left" Background="Transparent" Margin="0,0,14,0" ToolTip="Found from the cable type. Change it if an adapter or a dock makes it wrong. The USB switch and Hands-off detection use it."><TextBlock Text="This computer is" VerticalAlignment="Center"/>
              <ContentControl Style="{StaticResource Info}"/></StackPanel>
            <ComboBox x:Name="EditThisIs" Grid.Column="1"/></Grid>
          <UniformGrid Columns="2">
            <StackPanel Orientation="Horizontal" HorizontalAlignment="Left" Background="Transparent" Margin="0,0,0,14" ToolTip="Pressing the button of your USB switch also switches the monitors. The first time, the app asks you to press it once so it learns the devices."><CheckBox x:Name="FollowUsb" Content="Follow a USB switch"/>
              <ContentControl Style="{StaticResource Info}"/>
              <Button x:Name="UsbAgain" Style="{StaticResource Icon}" Content="&#xE72C;" FontSize="12" Margin="4,-8" ToolTip="Learn the USB switch again, for example after moving it to another USB port"/></StackPanel>
            <StackPanel Orientation="Horizontal" HorizontalAlignment="Left" Background="Transparent" Margin="0,0,0,14" ToolTip="Starts in the system tray. Turn it on for both computers so each one can detect a hands-off."><CheckBox x:Name="AutoStart" Content="Start with Windows"/>
              <ContentControl Style="{StaticResource Info}"/></StackPanel>
            <StackPanel Orientation="Horizontal" HorizontalAlignment="Left" Background="Transparent" Margin="0,0,0,18" ToolTip="Searches Bing with the monitor's model name only, once per model. When off, the app draws the monitor itself."><CheckBox x:Name="WebPhotos" Content="Monitor photos from the web"/>
              <ContentControl Style="{StaticResource Info}"/></StackPanel>
          </UniformGrid>
          <StackPanel Orientation="Horizontal"><Button x:Name="Save" Tag="On" Content="Save" MinWidth="110" Margin="0,0,10,0"/>
            <Button x:Name="Redetect" Content="Re-detect" ToolTip="Forgets the monitors shown here and sets them up again"/></StackPanel>
        </StackPanel></ScrollViewer>
      </Grid>
    </DockPanel>
  </Grid>
</Window>
'@)
$ui = @{}
'Main', 'AuraLaptop', 'AuraPc', 'ToggleSettings', 'Refresh', 'Warning', 'StatusDot', 'Status', 'Progress', 'Desk', 'Cables', 'Rows',
'BigLaptop', 'BigLaptopText', 'BigLaptopNote', 'BigPc', 'BigPcText', 'BigPcNote', 'Settings', 'EditLaptop', 'EditPc', 'EditRows', 'EditThisIs',
'FollowUsb', 'UsbAgain', 'AutoStart', 'WebPhotos', 'Save', 'Redetect' | ForEach-Object { $ui[$_] = $win.FindName($_) }

# One monitor on the desk: picture, name with its "i", result of the last action, and the port the cable goes to.
$RowXaml = @'
<Grid xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml" Margin="8,0">
  <Grid.RowDefinitions><RowDefinition Height="Auto"/><RowDefinition Height="Auto"/><RowDefinition/><RowDefinition Height="Auto"/></Grid.RowDefinitions>
  <Button x:Name="Tile" Style="{DynamicResource Tile}"><Grid Height="190">
    <Ellipse x:Name="Glow" Margin="-6,4"/>
    <Viewbox x:Name="Drawn" Margin="20,16"><Grid Width="240" Height="180">
      <Border VerticalAlignment="Top" Height="140" CornerRadius="7" Background="#0A0C12" BorderBrush="#4A5268" BorderThickness="2"><Border Margin="5,5,5,9" CornerRadius="3">
        <Border.Background><LinearGradientBrush StartPoint="0,0" EndPoint="1,1"><GradientStop Color="#2A3352" Offset="0"/><GradientStop Color="#161A28" Offset="1"/></LinearGradientBrush></Border.Background></Border></Border>
      <Rectangle Width="26" Height="32" Fill="#3A4157" VerticalAlignment="Bottom" Margin="0,0,0,8"/><Rectangle Width="96" Height="8" RadiusX="4" RadiusY="4" Fill="#4A5268" VerticalAlignment="Bottom"/></Grid></Viewbox>
    <Image x:Name="Photo" Stretch="Uniform" Margin="10,10" RenderOptions.BitmapScalingMode="HighQuality" Visibility="Collapsed"/>
  </Grid></Button>
  <DockPanel x:Name="Head" Grid.Row="1" HorizontalAlignment="Center" Margin="0,4,0,0" Background="Transparent">
    <Ellipse x:Name="Dot" Width="8" Height="8" Margin="0,1,8,0"/><ContentControl x:Name="Info" DockPanel.Dock="Right" Style="{DynamicResource Info}"/>
    <TextBlock x:Name="Title" FontSize="15" FontWeight="SemiBold" TextWrapping="Wrap" TextAlignment="Center"/></DockPanel>
  <TextBlock x:Name="State" Grid.Row="2" TextWrapping="Wrap" TextAlignment="Center" Margin="0,4,0,0"/>
  <Border x:Name="Chip" Grid.Row="3" CornerRadius="11" Padding="12,3" HorizontalAlignment="Center" Margin="0,8,0,0" Background="#1E2230" BorderThickness="1.5"><TextBlock x:Name="Port" FontWeight="SemiBold"/></Border>
</Grid>
'@
$EditXaml = @'
<Grid xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml" Margin="0,0,0,10">
  <Grid.ColumnDefinitions><ColumnDefinition Width="84"/><ColumnDefinition/><ColumnDefinition Width="140"/><ColumnDefinition Width="140"/><ColumnDefinition Width="72"/></Grid.ColumnDefinitions>
  <Button x:Name="NextPhoto" Padding="6,4" Height="52" ToolTip="Try another photo"><Image x:Name="Photo" Stretch="Uniform"/></Button>
  <TextBox x:Name="Title" ToolTip="Name shown for this monitor" Grid.Column="1" Margin="10,0,0,0" VerticalAlignment="Center"/>
  <ComboBox x:Name="Laptop" Grid.Column="2" Margin="10,0,0,0" IsEditable="True" VerticalAlignment="Center"/><ComboBox x:Name="Pc" Grid.Column="3" Margin="10,0,0,0" IsEditable="True" VerticalAlignment="Center"/>
  <Button x:Name="Test" Grid.Column="4" Margin="10,0,0,0" Padding="6,7" VerticalAlignment="Center" Content="Test" ToolTip="Switches this monitor away for about 8 seconds, then checks if this computer can bring it back. It asks you first."/>
</Grid>
'@

$win.Title = if ($DryRun) { "$AppName (dry run)" } else { $AppName }
$win.MaxHeight = [Windows.SystemParameters]::WorkArea.Height

# Icon of the window, the taskbar and the tray. The app still works if the file is missing.
$iconPath = Join-Path $PSScriptRoot 'MonitorSwitcher.ico'
$icon = [Drawing.SystemIcons]::Application
if (Test-Path -LiteralPath $iconPath) {
    $win.Icon = [Windows.Media.Imaging.BitmapFrame]::Create((New-Object Uri $iconPath), 'None', 'OnLoad')
    $icon = New-Object Drawing.Icon $iconPath, ([Windows.Forms.SystemInformation]::SmallIconSize)
}
$handle = (New-Object Windows.Interop.WindowInteropHelper $win).EnsureHandle()
[Taskbar]::ForgetHiddenStart($handle)
[Taskbar]::Register($handle, 'MonitorInputSwitcher', $AppName, "$iconPath,0", "wscript.exe `"$PSScriptRoot\Start MonitorSwitcher.vbs`"")

# Dark title bar in the window's own color.
$value = 1; [void][Native]::DwmSetWindowAttribute($handle, 20, [ref]$value, 4)
$value = 0x18110F; [void][Native]::DwmSetWindowAttribute($handle, 35, [ref]$value, 4)

function Set-Message($text, $color) { $script:message = @{ Text = $text; Color = $color } }

function Set-Text($block, $text, $color) { $block.Text = $text; $block.Foreground = $brushes.ConvertFromString($color) }

function Start-Fade($element, $property, [double]$to, [double]$seconds) {
    $element.BeginAnimation($property, (New-Object Windows.Media.Animation.DoubleAnimation $to, ([Windows.Duration][TimeSpan]::FromSeconds($seconds))))
}

# Accepts "HDMI1 (17)", "17" or "0x11". Returns 0 when it is not a valid input value.
function ConvertTo-InputValue([string]$text) {
    if ($text -match '\((\d{1,3})\)\s*$' -or $text -match '^\s*(\d{1,3})\s*$') { $n = [int]$Matches[1] }
    elseif ($text -match '^\s*0x([0-9A-Fa-f]{1,2})\s*$') { $n = [Convert]::ToInt32($Matches[1], 16) }
    else { $n = 0 }
    if ($n -le 255) { $n } else { 0 }
}

# Look of a switch button: Busy while switching to it, On when the monitors are on that input.
function Get-ButtonState([string]$target, [string]$instance, [bool]$active) {
    if ($job -and $busyTarget -and ($busyTarget -eq "$target|" -or $busyTarget -eq "$target|$instance")) { 'Busy' }
    elseif ($active) { 'On' } else { 'Off' }
}

# --- Photos --------------------------------------------------------------------------------------
function Get-PhotoPath([string]$instance) {
    if ($models[$instance]) { Join-Path $PSScriptRoot "images\$($models[$instance] -replace '[^\w\- ]', '_').png" }
}

# Loads a picture without keeping the file open, so it can be replaced.
function Get-Photo([string]$instance) {
    $path = Get-PhotoPath $instance
    if (-not $path -or -not (Test-Path -LiteralPath $path)) { return }
    try {
        $image = New-Object Windows.Media.Imaging.BitmapImage
        $image.BeginInit(); $image.CacheOption = 'OnLoad'; $image.CreateOptions = 'IgnoreImageCache'; $image.UriSource = New-Object Uri $path; $image.EndInit()
        $image
    } catch { }
}

# Shows the pictures again, for example after a download.
function Show-Photos {
    foreach ($id in $rows.Keys) {
        $image = Get-Photo $id; $photo = $rows[$id].FindName('Photo'); $drawn = $rows[$id].FindName('Drawn')
        if ($image) { $photo.Source = $image; $photo.Visibility = 'Visible'; $drawn.Visibility = 'Collapsed'; $photo.Opacity = 0; Start-Fade $photo ([Windows.UIElement]::OpacityProperty) 1 0.5 }
        else { $photo.Visibility = 'Collapsed'; $drawn.Visibility = 'Visible' }
    }
    foreach ($e in $editors) { $e.Photo.Source = Get-Photo $e.Monitor.Instance }
}

# Looks for one missing picture at a time. Failed models are not asked again until the next start.
function Update-Photo {
    if ($photoJob) {
        if (-not $photoJob.Task.IsCompleted) { return }
        $j = $photoJob; $script:photoJob = $null
        if (-not $j.Task.IsFaulted -and $j.Task.Result) { Show-Photos }
        elseif ($j.Asked) { Set-Message "No photo found for $($j.Model). Check the internet connection." $Amber; Update-Ui }
        return
    }
    if (-not $config.WebPhotos -or -not $scanned) { return }
    foreach ($id in $rows.Keys) {
        $model = $models[$id]
        if (-not $model -or $photoTried[$model]) { continue }
        $photoTried[$model] = $true
        $path = Get-PhotoPath $id
        if (Test-Path -LiteralPath $path) { continue }
        $script:photoJob = @{ Task = [Photo]::Fetch($model, $path, 0); Model = $model }
        return
    }
}

function Request-NextPhoto([string]$instance) {
    $model = $models[$instance]
    if ($photoJob -or -not $model) { return }
    if (-not $ui.WebPhotos.IsChecked) { Set-Message 'Turn on monitor photos from the web first.' $Amber; Update-Ui; return }
    $photoIndex[$model] = 1 + [int]$photoIndex[$model]
    $script:photoJob = @{ Task = [Photo]::Fetch($model, (Get-PhotoPath $instance), $photoIndex[$model]); Model = $model; Asked = $true }
}

# --- Desk ----------------------------------------------------------------------------------------
# The computer a click on this monitor switches to.
function Get-OtherTarget($m) {
    $now = if ($live[$m.Instance]) { $live[$m.Instance].Current }
    if ($now -eq $m.LaptopInput) { 'Pc' } elseif ($now -eq $m.PcInput) { 'Laptop' } else { Get-ThisIs }
}

function New-InfoTip($lines, $note) {
    $panel = New-Object Windows.Controls.StackPanel
    foreach ($line in $lines) {
        $row = New-Object Windows.Controls.DockPanel; $row.Margin = '0,1'
        $a = New-Object Windows.Controls.TextBlock; $a.Text = $line[0]; $a.Width = 82; $a.Opacity = 0.65
        $b = New-Object Windows.Controls.TextBlock; $b.Text = $line[1]; $b.TextWrapping = 'Wrap'
        [void]$row.Children.Add($a); [void]$row.Children.Add($b); [void]$panel.Children.Add($row)
    }
    if ($note) { $n = New-Object Windows.Controls.TextBlock; $n.Text = $note; $n.TextWrapping = 'Wrap'; $n.MaxWidth = 290; $n.Opacity = 0.85; $n.Margin = '0,8,0,0'; $n.HorizontalAlignment = 'Left'; [void]$panel.Children.Add($n) }
    $panel
}

# Draws the cables once the current layout is done.
function Request-Cables { [void]$win.Dispatcher.BeginInvoke([Windows.Threading.DispatcherPriority]::Loaded, [Action] { Update-Cables }) }

# Draws a cable from each computer to each monitor. The one in use glows and its dots move.
function Update-Cables {
    $canvas = $ui.Cables
    if (-not $win.IsVisible -or $win.WindowState -eq 'Minimized' -or $showSettings) { $canvas.Children.Clear(); $script:cableKey = $null; return }
    $cables = @(); $monitors = @(Get-Monitors); $n = 0
    foreach ($m in $monitors) {
        $chip = $rows[$m.Instance].FindName('Chip')
        $end = $chip.TranslatePoint((New-Object Windows.Point ($chip.ActualWidth / 2), $chip.ActualHeight), $canvas)
        foreach ($target in 'Laptop', 'Pc') {
            $from = $ui["Big$target"]
            $start = $from.TranslatePoint((New-Object Windows.Point ($from.ActualWidth / 2), 0), $canvas)
            $x = [int]($start.X + ($n - ($monitors.Count - 1) / 2) * 26); $y = [int]$start.Y; $ex = [int]$end.X; $ey = [int]$end.Y; $mid = [int](($y + $ey) / 2)
            $on = $live[$m.Instance] -and -not $live[$m.Instance].Error -and $live[$m.Instance].Current -eq $m."${target}Input"
            $cables += @{ Path = "M $x,$y C $x,$mid $ex,$mid $ex,$ey"; Target = $target; On = $on }
        }
        $n++
    }
    $key = ($cables | ForEach-Object { "$($_.Path)$($_.On)" }) -join ';'
    if ($key -eq $cableKey) { return }
    $script:cableKey = $key
    $canvas.Children.Clear()
    foreach ($c in $cables | Sort-Object { [int][bool]$_.On }) {
        $layers = @(, @(1.5, 0.8, '#3A4258'))          # thickness, opacity, color
        if ($c.On) { $layers = @(10, 0.22, $Accent[$c.Target]), @(3, 1, $Accent[$c.Target]), @(3, 0.95, '#FFFFFF') }
        foreach ($layer in $layers) {
            $p = New-Object Windows.Shapes.Path
            $p.Data = [Windows.Media.Geometry]::Parse($c.Path); $p.StrokeThickness = $layer[0]; $p.Stroke = $brushes.ConvertFromString($layer[2]); $p.Opacity = 0
            if ($layer[2] -eq '#FFFFFF') {
                $p.StrokeDashArray = '0,6'; $p.StrokeDashCap = 'Round'
                $flow = New-Object Windows.Media.Animation.DoubleAnimation 0, -6, ([Windows.Duration][TimeSpan]::FromSeconds(0.9))
                $flow.RepeatBehavior = [Windows.Media.Animation.RepeatBehavior]::Forever
                [Windows.Media.Animation.Timeline]::SetDesiredFrameRate($flow, 24)
                $p.BeginAnimation([Windows.Shapes.Shape]::StrokeDashOffsetProperty, $flow)
            }
            Start-Fade $p ([Windows.UIElement]::OpacityProperty) $layer[1] 0.45
            [void]$canvas.Children.Add($p)
        }
    }
}

# Shows the current state. Monitors are only rebuilt when their list changed, so animations stay smooth.
function Update-Ui {
    $monitors = @(Get-Monitors)
    $silent = @($live.Keys | Where-Object { $_ -notin $monitors.Instance })     # connected, never answered
    # Same order as on the desk, from left to right.
    $ids = @(@($monitors.Instance) + $silent | Where-Object { $_ } | Sort-Object { if ($live[$_]) { $live[$_].X } else { 99999 } })
    $key = $ids -join '|'
    if ($key -ne $script:rowsKey) {
        $script:rowsKey = $key
        $ui.Rows.Children.Clear(); $script:rows = @{}
        foreach ($id in $ids) {
            $row = [Windows.Markup.XamlReader]::Parse($RowXaml)
            $row.FindName('Tile').Uid = $id
            $row.FindName('Tile').Add_Click({
                $id = $this.Uid; $m = Get-Monitors | Where-Object Instance -eq $id
                if ($m) { Start-Switch (Get-OtherTarget $m) $id }
            })
            $rows[$id] = $row
            [void]$ui.Rows.Children.Add($row)
        }
        Show-Photos
    }

    $names = @{ Laptop = $config.LaptopName; Pc = $config.PcName }
    $thisIs = Get-ThisIs
    foreach ($target in 'Laptop', 'Pc') {
        $on = @($monitors | Where-Object { $live[$_.Instance] -and $live[$_.Instance].Current -eq $_."${target}Input" }).Count
        $button = $ui["Big$target"]
        $button.Tag = Get-ButtonState $target '' ($monitors.Count -and $on -eq $monitors.Count)
        $button.ToolTip = "Switch every monitor to $($names[$target])"
        $ui["Big${target}Text"].Text = $names[$target]
        $ui["Big${target}Note"].Text = "Ctrl+Alt+$(if ($target -eq 'Laptop') { 1 } else { 2 })$(if ($target -eq $thisIs) { ', this computer' })"
        Start-Fade $ui["Aura$target"] ([Windows.UIElement]::OpacityProperty) $(if ($monitors.Count) { $on / $monitors.Count } else { 0 }) 0.6
    }

    foreach ($m in $monitors) {
        $row = $rows[$m.Instance]; $state = $live[$m.Instance]; $to = Get-OtherTarget $m
        $showing = if (-not $state) { $null } elseif ($state.Current -eq $m.LaptopInput) { 'Laptop' } elseif ($state.Current -eq $m.PcInput) { 'Pc' }
        $busy = (Get-ButtonState 'Laptop' $m.Instance $false) -eq 'Busy' -or (Get-ButtonState 'Pc' $m.Instance $false) -eq 'Busy'
        $color = if ($showing) { $Accent[$showing] } else { '#5A6278' }
        $row.FindName('Title').Text = $m.Name
        $row.FindName('Dot').Fill = $brushes.ConvertFromString($(if (-not $state) { $Muted } elseif ($state.Error) { $Red } else { $Green }))
        $row.FindName('Tile').Tag = if ($busy) { 'Switching...' } elseif (-not $state) { 'Not reachable from here' } else { "Switch to $($names[$to])" }
        [Windows.Automation.AutomationProperties]::SetName($row.FindName('Tile'), "$($m.Name): switch to $($names[$to])")
        $row.FindName('Tile').Opacity = if ($state) { 1 } else { 0.4 }
        $row.FindName('Port').Text = if (-not $state) { 'Not reachable' } elseif ($state.Error) { 'No answer' } else { Get-InputName $state.Current }
        $row.FindName('Chip').BorderBrush = $brushes.ConvertFromString($color)
        $glow = New-Object Windows.Media.RadialGradientBrush
        $glow.GradientStops.Add((New-Object Windows.Media.GradientStop ([Windows.Media.ColorConverter]::ConvertFromString(($color -replace '#', '#66'))), 0))
        $glow.GradientStops.Add((New-Object Windows.Media.GradientStop ([Windows.Media.ColorConverter]::ConvertFromString(($color -replace '#', '#00'))), 1))
        $row.FindName('Glow').Fill = $glow

        # Only results and problems are written out. Everything else is in the "i".
        $s = $rowStatus[$m.Instance]
        if (-not $s -and $m.CanReturn -eq 'no') { $s = @{ Text = "Cannot be brought back from here: use the monitor's own button."; Color = $Amber } }
        elseif ($s -and $m.CanReturn -eq 'no' -and $s.Color -eq $Green) { $s = @{ Text = "$($s.Text). To come back, use the monitor's own button."; Color = $Amber } }
        if ($s) { Set-Text $row.FindName('State') $s.Text $s.Color; $row.FindName('State').Visibility = 'Visible' } else { $row.FindName('State').Visibility = 'Collapsed' }

        $lines = @(, @('Showing', $(if ($showing) { "$($names[$showing])" } else { 'Unknown' })))
        if ($state.Connection) { $lines += , @('Cable', "$($state.Connection) to this computer") }
        $lines += , @('Inputs', (@($m.Inputs | ForEach-Object { Get-InputName $_ }) -join ', '))
        $lines += , @('Return', $(switch ($m.CanReturn) { 'yes' { 'This computer can bring it back' } 'no' { 'This computer cannot bring it back' } default { 'Not tested yet' } }))
        $note = if (-not $state) { "Windows does not see it now. Use the monitor's own button." }
            elseif ($state.Error) { "It does not answer. Turn on DDC/CI in the monitor's own menu, or try without the dock." }
            elseif (-not $m.CanReturn) { 'Settings > Test checks if this computer can bring it back after switching away.' }
        foreach ($part in 'Head', 'Chip') { $row.FindName($part).ToolTip = New-InfoTip $lines $note }
    }
    foreach ($id in $silent) {
        $row = $rows[$id]
        $row.FindName('Title').Text = if ($models[$id]) { $models[$id] } else { ($id -split '\\')[1] }
        $row.FindName('Dot').Fill = $brushes.ConvertFromString($Red)
        $row.FindName('Tile').Tag = 'No answer'; $row.FindName('Tile').Opacity = 0.4
        $row.FindName('Port').Text = 'No answer'; $row.FindName('Chip').BorderBrush = $brushes.ConvertFromString($Red)
        Set-Text $row.FindName('State') "Turn on DDC/CI in the monitor's own menu." $Red
        $row.FindName('Head').ToolTip = "Windows sees this monitor, but it does not answer DDC/CI commands. Turn on DDC/CI in the monitor's own menu, or try without the dock, then refresh."
    }

    $c = Get-Computer
    $status = if ($job) { @{ Text = $busyText; Color = $Muted } } elseif ($message.Text) { $message }
        elseif ($c.FollowUsb) { @{ Text = 'Ready. The monitors follow the USB switch.'; Color = $Muted } } else { @{ Text = 'Ready'; Color = $Muted } }
    Set-Text $ui.Status $status.Text $status.Color
    $ui.StatusDot.Fill = $brushes.ConvertFromString($(if ($job) { $Accent.Laptop } elseif ($status.Color -eq $Muted) { $Green } else { $status.Color }))
    $ui.Progress.Visibility = if ($job -or $usbLearn) { 'Visible' } else { 'Hidden' }
    $ui.Main.IsHitTestVisible = -not $job
    $ui.FollowUsb.IsChecked = $c.FollowUsb -or [bool]$usbLearn
    $ui.UsbAgain.Visibility = if ($c.UsbIds -and -not $usbLearn) { 'Visible' } else { 'Collapsed' }
    $ui.ToggleSettings.Content = [string][char]$(if ($showSettings) { 0xE72B } else { 0xE713 })
    $ui.ToggleSettings.ToolTip = if ($showSettings) { 'Back' } else { 'Settings' }
    if ($hotkeyWarning) { $ui.Warning.ToolTip = $hotkeyWarning; $ui.Warning.Visibility = 'Visible' }

    if (-not $showSettings) { $script:editKey = $null }
    elseif ($editKey -ne $key) { $script:editKey = $key; Initialize-Settings $monitors }
    $view = if ($showSettings) { 'Settings' } else { 'Desk' }
    if ($view -ne $script:shownView) {
        $script:shownView = $view
        $ui.Desk.Visibility = if ($showSettings) { 'Collapsed' } else { 'Visible' }
        $ui.Settings.Visibility = if ($showSettings) { 'Visible' } else { 'Collapsed' }
        $ui[$view].Opacity = 0; Start-Fade $ui[$view] ([Windows.UIElement]::OpacityProperty) 1 0.3
    }
    Request-Cables     # after the layout is done

    $trayLaptop.Text = "$($config.LaptopName)`tCtrl+Alt+1"
    $trayPc.Text = "$($config.PcName)`tCtrl+Alt+2"
}

# Fills the settings fields. Only done when they open or the monitors changed, so typed text is not lost.
function Initialize-Settings($monitors) {
    $ui.EditLaptop.Text = $config.LaptopName; $ui.EditPc.Text = $config.PcName
    $ui.EditThisIs.Items.Clear()
    [void]$ui.EditThisIs.Items.Add($config.LaptopName); [void]$ui.EditThisIs.Items.Add($config.PcName)
    $ui.EditThisIs.SelectedIndex = if ((Get-ThisIs) -eq 'Laptop') { 0 } else { 1 }
    $ui.AutoStart.IsChecked = Test-Path -LiteralPath (Join-Path ([Environment]::GetFolderPath('Startup')) 'Monitor Input Switcher.lnk')
    $ui.WebPhotos.IsChecked = [bool]$config.WebPhotos
    $ui.EditRows.Children.Clear(); $script:editors = @()
    foreach ($m in $monitors) {
        $row = [Windows.Markup.XamlReader]::Parse($EditXaml)
        $row.FindName('Title').Text = $m.Name
        $row.FindName('Photo').Source = Get-Photo $m.Instance
        foreach ($target in 'Laptop', 'Pc') {
            $value = $m."${target}Input"; $box = $row.FindName($target)
            $box.ToolTip = "Input for $(if ($target -eq 'Laptop') { $config.LaptopName } else { $config.PcName }). Pick one, or type its number."
            foreach ($i in @($m.Inputs) + $value | Select-Object -Unique) { [void]$box.Items.Add("$(Get-InputName $i) ($i)") }
            $box.Text = "$(Get-InputName $value) ($value)"
        }
        $b = $row.FindName('NextPhoto'); $b.Uid = $m.Instance; $b.Add_Click({ Request-NextPhoto $this.Uid })
        $b = $row.FindName('Test'); $b.Uid = $m.Instance
        $b.Add_Click({ $id = $this.Uid; if (Save-Settings -KeepOpen) { Start-ReturnTest $id } })
        $script:editors += @{ Monitor = $m; Name = $row.FindName('Title'); Laptop = $row.FindName('Laptop'); Pc = $row.FindName('Pc'); Photo = $row.FindName('Photo') }
        [void]$ui.EditRows.Children.Add($row)
    }
}

function Save-Settings([switch]$KeepOpen) {
    foreach ($e in $editors) {
        if (-not (ConvertTo-InputValue $e.Laptop.Text) -or -not (ConvertTo-InputValue $e.Pc.Text)) {
            [void][Windows.MessageBox]::Show($win, "Choose an input from the list for $($e.Name.Text), or type a number from 1 to 255.", $AppName)
            return $false
        }
    }
    if ($ui.EditLaptop.Text.Trim()) { $config.LaptopName = $ui.EditLaptop.Text.Trim() }
    if ($ui.EditPc.Text.Trim()) { $config.PcName = $ui.EditPc.Text.Trim() }
    foreach ($e in $editors) {
        $laptop = ConvertTo-InputValue $e.Laptop.Text; $pc = ConvertTo-InputValue $e.Pc.Text
        if ($laptop -ne $e.Monitor.LaptopInput -or $pc -ne $e.Monitor.PcInput) { $e.Monitor.CanReturn = $null }
        $e.Monitor.LaptopInput = $laptop; $e.Monitor.PcInput = $pc
        if ($e.Name.Text.Trim()) { $e.Monitor.Name = $e.Name.Text.Trim() }
    }
    $config.WebPhotos = [bool]$ui.WebPhotos.IsChecked
    (Get-Computer).ThisIs = ('Laptop', 'Pc')[$ui.EditThisIs.SelectedIndex]
    $saved = Save-Config
    if (-not $KeepOpen) {
        if ($saved) { Set-Message 'Settings saved.' $Green; $script:showSettings = $false }
        Update-Ui
    }
    $saved
}

foreach ($b in $ui.BigLaptop, $ui.BigPc) { $b.Add_Click({ Start-Switch ($this.Uid -split '\|')[0] }) }
$ui.Refresh.Add_Click({ Set-Message '' $null; $rowStatus.Clear(); $seen.Clear(); Start-Scan })
$ui.ToggleSettings.Add_Click({ $script:showSettings = -not $showSettings; Update-Ui })
$ui.Save.Add_Click({ [void](Save-Settings) })
$ui.Redetect.Add_Click({ $script:editKey = $null; Start-Scan -Reset })
$ui.FollowUsb.Add_Click({ Set-FollowUsb $this.IsChecked })
$ui.UsbAgain.Add_Click({ Set-FollowUsb $true -Again })
$ui.AutoStart.Add_Click({
    try { Set-Message (& "$PSScriptRoot\Startup.ps1" -Remove:(-not $this.IsChecked)) $Green }
    catch { Set-Message "Could not change Windows startup: $($_.Exception.Message)" $Red; $this.IsChecked = -not $this.IsChecked }
    Update-Ui
})
$ui.Desk.Add_SizeChanged({ Request-Cables })
$win.Add_IsVisibleChanged({ Request-Cables })
$win.Add_StateChanged({ Update-Cables })

# --- Tray ----------------------------------------------------------------------------------------
function Show-Window { $win.Show(); $win.WindowState = 'Normal'; [void]$win.Activate() }

$app = New-Object Windows.Application
$app.ShutdownMode = 'OnExplicitShutdown'
$app.Add_SessionEnding({ $script:exiting = $true })

$menu = New-Object Windows.Forms.ContextMenuStrip
$trayLaptop = $menu.Items.Add('Laptop'); $trayLaptop.Add_Click({ Start-Switch 'Laptop' })
$trayPc = $menu.Items.Add('PC'); $trayPc.Add_Click({ Start-Switch 'Pc' })
[void]$menu.Items.Add('-')
$menu.Items.Add('Open').Add_Click({ Show-Window })
$menu.Items.Add('Exit').Add_Click({ $script:exiting = $true; $app.Shutdown() })

$tray = New-Object Windows.Forms.NotifyIcon
$tray.Icon = $icon; $tray.Text = $AppName; $tray.ContextMenuStrip = $menu; $tray.Visible = $true
$tray.Add_MouseClick({ if ($_.Button -eq 'Left') { Show-Window } })

$win.Add_Closing({
    if ($exiting) { return }
    $_.Cancel = $true
    $win.Hide()
    if (-not $trayTipShown) { $script:trayTipShown = $true; $tray.ShowBalloonTip(3000, $AppName, 'Still running here. Right-click this icon to switch or exit.', 'None') }
})

# --- Start ---------------------------------------------------------------------------------------
$window = New-Object MessageWindow
$taken = @(1, 2 | Where-Object { -not $window.Register($_) } | ForEach-Object { "Ctrl+Alt+$_" })
if ($taken) {
    $hotkeyWarning = "Already used by another program: $($taken -join ' and '). The buttons and the tray menu still work."
    $tray.ShowBalloonTip(5000, $AppName, $hotkeyWarning, 'Warning')
}

$timer = New-Object Windows.Threading.DispatcherTimer
$timer.Interval = [TimeSpan]::FromMilliseconds(100)
$timer.Add_Tick({
    if ($showSignal.WaitOne(0)) { Show-Window }
    if ($window.Pressed) {
        $id = $window.Pressed; $window.Pressed = 0
        Start-Switch $(if ($id -eq 1) { 'Laptop' } else { 'Pc' })
    }
    Update-Usb
    if ($pending -and -not $job) { $target = $pending; $script:pending = $null; Start-Switch $target '' 'Hands-off detected: ' }
    Update-Poll
    Update-Photo
    if ($job -and $job.Task.IsCompleted) {
        $j = $job; $script:job = $null; $script:busyTarget = $null
        try { & $j.Done $j.Task.Result $j.Data } catch { Set-Message "Error: $($_.Exception.Message)" $Red }
        Update-Ui
    }
    # A monitor appeared or disappeared: look again once things are stable, but keep open settings intact.
    if (-not $job -and -not $showSettings -and $window.DisplayChanged -ne [DateTime]::MinValue -and ([DateTime]::Now - $window.DisplayChanged).TotalSeconds -gt 2) {
        $window.DisplayChanged = [DateTime]::MinValue
        Start-Scan
    }
})

try {
    Import-Config
    Start-Scan
    $timer.Start()
    if (-not $Minimized) { Show-Window }
    [void]$app.Run()
} catch {
    [void][Windows.MessageBox]::Show("$_`n$($_.ScriptStackTrace)", $AppName, 'OK', 'Error')
} finally {
    $timer.Stop()
    1, 2 | ForEach-Object { $window.Unregister($_) }
    $tray.Visible = $false; $tray.Dispose()
    $mutex.ReleaseMutex()
}
