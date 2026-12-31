// A window to paste into, for insert.ps1. Tells only how much is in it and whether that is a bowl of noodles.
using System; using System.IO; using System.Windows.Forms;
static class P {
    [STAThread] static void Main(string[] a) {
        var f = new Form { Text = "Insert target", Width = 500, Height = 260, StartPosition = FormStartPosition.Manual, Left = 300, Top = 200, TopMost = true };
        var t = new RichTextBox { Dock = DockStyle.Fill };
        t.TextChanged += (s, e) => File.WriteAllText(a[0], "length " + t.TextLength + " noodles " + t.Text.Contains("\U0001F35C"));
        f.Controls.Add(t); f.Shown += (s, e) => f.Activate(); Application.Run(f);
    }
}
