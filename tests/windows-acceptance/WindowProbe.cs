// Read-only probes; no input, window messages, shell mutation, or code execution from the PE.
using System;
using System.Runtime.InteropServices;

public static class EVoiceVmProbe {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint command);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongW")] static extern int GetWindowLong(IntPtr hwnd, int index);
    [DllImport("user32.dll", EntryPoint = "GetClassLongPtrW")] static extern UIntPtr GetClassLongPtr(IntPtr hwnd, int index);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref ThreadInfo info);
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int l, t, r, b; }
    [StructLayout(LayoutKind.Sequential)] struct ThreadInfo {
        public uint size, flags;
        public IntPtr active, focus, capture, menuOwner, moveSize, caret;
        public Rect caretRect;
    }
    [StructLayout(LayoutKind.Sequential)] struct TrayId {
        public uint size;
        public IntPtr hwnd;
        public uint id;
        public Guid guid;
    }
    [DllImport("shell32.dll")] static extern int Shell_NotifyIconGetRect(ref TrayId id, out Rect bounds);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr LoadLibraryEx(string path, IntPtr unused, uint flags);
    [DllImport("kernel32.dll", EntryPoint="FindResourceW", ExactSpelling=true)]
    static extern IntPtr FindResource(IntPtr module, IntPtr name, IntPtr type);
    [DllImport("kernel32.dll")] static extern uint SizeofResource(IntPtr module, IntPtr resource);
    [DllImport("kernel32.dll")] static extern bool FreeLibrary(IntPtr module);

    public static uint GroupIconBytes(string exe) {
        // LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE. No entry point is called.
        IntPtr module = LoadLibraryEx(exe, IntPtr.Zero, 0x22);
        if (module == IntPtr.Zero) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        try {
            IntPtr group = FindResource(module, new IntPtr(101), new IntPtr(14)); // RT_GROUP_ICON
            return group == IntPtr.Zero ? 0 : SizeofResource(module, group);
        } finally { FreeLibrary(module); }
    }
    public static uint Owner(IntPtr hwnd) {
        uint id; return GetWindowThreadProcessId(hwnd, out id) != 0 ? id : 0;
    }
    public static IntPtr Window(string cls, uint pid) {
        IntPtr w = IntPtr.Zero;
        while ((w = FindWindowEx(IntPtr.Zero, w, cls, null)) != IntPtr.Zero)
            if (pid == 0 || Owner(w) == pid) return w;
        return IntPtr.Zero;
    }
    public static bool Visible(IntPtr hwnd) { return IsWindowVisible(hwnd); }
    public static uint ExStyle(IntPtr hwnd) { return unchecked((uint)GetWindowLong(hwnd, -20)); }
    public static bool HasClassIcon(IntPtr hwnd) { return GetClassLongPtr(hwnd, -14) != UIntPtr.Zero; }
    public static bool PopupMenuOpen(IntPtr owner) {
        uint pid, thread = GetWindowThreadProcessId(owner, out pid);
        if (thread == 0) return false;
        IntPtr menu = Window("EVoiceMenu", pid);
        const uint GetOwner = 4;
        if (IsWindowVisible(menu) && GetWindow(menu, GetOwner) == owner) return true;
        var i = new ThreadInfo(); i.size = (uint)Marshal.SizeOf(typeof(ThreadInfo));
        return GetGUIThreadInfo(thread, ref i) && (i.flags & 0x10) != 0 && i.menuOwner == owner;
    }
    public static bool TrayRect(IntPtr owner) {
        var i = new TrayId(); i.size = (uint)Marshal.SizeOf(typeof(TrayId)); i.hwnd = owner; i.id = 1;
        Rect r; return Shell_NotifyIconGetRect(ref i, out r) == 0 && r.r > r.l && r.b > r.t;
    }
}
