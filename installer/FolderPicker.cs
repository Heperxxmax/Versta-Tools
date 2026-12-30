using System;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;

static class FolderPicker
{
    const uint PickFolders = 0x20;
    const uint ForceFileSystem = 0x40;
    const uint FileSystemPath = 0x80058000;
    const int Cancelled = unchecked((int)0x800704C7);

    public static string Show(Window owner, string initial, string title, string confirm)
    {
        var dialog = (IFileDialog)new FileOpenDialog();
        try
        {
            dialog.SetOptions(dialog.GetOptions() | PickFolders | ForceFileSystem);
            dialog.SetTitle(title);
            dialog.SetOkButtonLabel(confirm);
            if (!String.IsNullOrEmpty(initial))
            {
                var id = typeof(IShellItem).GUID;
                IShellItem folder;
                if (SHCreateItemFromParsingName(initial, IntPtr.Zero, ref id, out folder) >= 0)
                {
                    try { dialog.SetFolder(folder); }
                    finally { Marshal.ReleaseComObject(folder); }
                }
            }

            int result = dialog.Show(new WindowInteropHelper(owner).Handle);
            if (result == Cancelled) return null;
            Marshal.ThrowExceptionForHR(result);
            var item = dialog.GetResult();
            try { return item.GetDisplayName(FileSystemPath); }
            finally { Marshal.ReleaseComObject(item); }
        }
        finally { Marshal.ReleaseComObject(dialog); }
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    static extern int SHCreateItemFromParsingName(string path, IntPtr bindContext, ref Guid iid, out IShellItem item);

    [ComImport, Guid("DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7")]
    class FileOpenDialog {}

    // Keep these methods in native vtable order, including the unused slots.
    [ComImport, Guid("42F85136-DB7E-439C-85F1-E4075D135FC8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IFileDialog
    {
        [PreserveSig] int Show(IntPtr owner);
        void SetFileTypes();
        void SetFileTypeIndex();
        void GetFileTypeIndex();
        void Advise();
        void Unadvise();
        void SetOptions(uint options);
        uint GetOptions();
        void SetDefaultFolder();
        void SetFolder(IShellItem folder);
        void GetFolder();
        void GetCurrentSelection();
        void SetFileName();
        void GetFileName();
        void SetTitle([MarshalAs(UnmanagedType.LPWStr)] string title);
        void SetOkButtonLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void SetFileNameLabel();
        IShellItem GetResult();
    }

    [ComImport, Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellItem
    {
        void BindToHandler();
        void GetParent();
        [return: MarshalAs(UnmanagedType.LPWStr)] string GetDisplayName(uint displayNameType);
    }
}
