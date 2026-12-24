# Does a window fly when a note that stays on top lies over it, and without taking the note along? Films a red window
# under a green note while the bar minimizes and restores it, into target\test\covered-down.png and covered-up.png:
# the red must close in on its icon, the green stay whole in every picture. Leaves the mouse alone; needs build-dev.ps1.
# -Keys: by pressing Windows+Down, and then Windows+D twice, which minimizes the user's windows for a moment: only while
# nobody uses the PC. Prints which windows were left minimized that were not before.
param([switch]$Keys)
. "$PSScriptRoot\lib.ps1"
NeedDev; StopRunning; StartBar $dev '--still'
$film="$out\covered.exe"; Remove-Item $film -EA 0
Add-Type -OutputAssembly $film -OutputType ConsoleApplication -ReferencedAssemblies System.Windows.Forms,System.Drawing -TypeDefinition 'using System;using System.Drawing;using System.Collections.Generic;using System.Diagnostics;using System.Threading;using System.Windows.Forms;using System.Runtime.InteropServices;
public class Covered{
[DllImport("user32.dll")]static extern bool SetProcessDpiAwarenessContext(IntPtr c);[DllImport("user32.dll")]static extern bool IsIconic(IntPtr h);
[DllImport("user32.dll")]static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);[DllImport("gdi32.dll")]static extern bool StretchBlt(IntPtr d,int x,int y,int w,int h,IntPtr s,int a,int b,int c,int e,int r);
class Note:Form{protected override CreateParams CreateParams{get{var p=base.CreateParams;p.ExStyle|=0x08000088;return p;}}}
[DllImport("user32.dll")]static extern void keybd_event(byte k,byte s,uint f,IntPtr e);[DllImport("user32.dll")]static extern IntPtr GetForegroundWindow();[DllImport("user32.dll")]static extern bool SetForegroundWindow(IntPtr h);
delegate bool Each(IntPtr h,IntPtr l);[DllImport("user32.dll")]static extern bool EnumWindows(Each e,IntPtr l);[DllImport("user32.dll")]static extern bool IsWindowVisible(IntPtr h);
static List<IntPtr> Down(){var o=new List<IntPtr>();EnumWindows((h,l)=>{if(IsWindowVisible(h)&&IsIconic(h))o.Add(h);return true;},IntPtr.Zero);return o;}
static void Win(byte k){uint x=k==0x28?1u:0u;keybd_event(0x5B,0,1,IntPtr.Zero);Thread.Sleep(30);keybd_event(k,0,x,IntPtr.Zero);Thread.Sleep(40);keybd_event(k,0,x|2,IntPtr.Zero);Thread.Sleep(20);keybd_event(0x5B,0,3,IntPtr.Zero);}
static void Film(string to,IntPtr bar,IntPtr h){Film(to,()=>PostMessageW(bar,0x8000+99,h,IntPtr.Zero));}
static void Film(string to,ThreadStart act){var b=Screen.PrimaryScreen.Bounds;int w=b.Width/4,d=b.Height/4,n=0;var pics=new List<Bitmap>();var at=new List<long>();new Thread(act).Start();var t=Stopwatch.StartNew();
 using(var s=Graphics.FromHwnd(IntPtr.Zero))while(t.ElapsedMilliseconds<900){var p=new Bitmap(w,d);using(var g=Graphics.FromImage(p)){var i=g.GetHdc();var o=s.GetHdc();at.Add(t.ElapsedMilliseconds);StretchBlt(i,0,0,w,d,o,0,0,b.Width,b.Height,0xCC0020);s.ReleaseHdc(o);g.ReleaseHdc(i);}pics.Add(p);}
 using(var sheet=new Bitmap(4*w,4*d)){using(var g=Graphics.FromImage(sheet))for(int k=0;k<pics.Count&&n<16;k+=1,n++){g.DrawImage(pics[k],n%4*w,n/4*d);g.DrawString(at[k]+" ms",new Font("Segoe UI",20),Brushes.Yellow,n%4*w,n/4*d);}sheet.Save(to);}
 for(int k=0;k<pics.Count;k++){int red=0,green=0;for(int y=0;y<d;y+=3)for(int x=0;x<w;x+=3){var c=pics[k].GetPixel(x,y);if(c.R>180&&c.G<60&&c.B<60)red++;if(c.G>180&&c.R<60&&c.B<60)green++;}Console.WriteLine(at[k]+" ms  red "+red+"  green "+green);}}
public static void Main(string[] a){SetProcessDpiAwarenessContext((IntPtr)(-4));var b=Screen.PrimaryScreen.Bounds;var bar=(IntPtr)long.Parse(a[0]);IntPtr h=IntPtr.Zero;
 var ui=new Thread(()=>{var f=new Form{BackColor=Color.Red,Text="covered test",StartPosition=FormStartPosition.Manual,Bounds=new Rectangle(b.Width/5,b.Height/8,b.Width/2,b.Height/2)};for(int i=0;i<6;i++)f.Controls.Add(new Label{Text="Line "+i+" of the test window, going on below the note",ForeColor=Color.White,Font=new Font("Segoe UI",30),AutoSize=true,Location=new Point(40,30+i*90)});
  f.TopMost=true;f.Show();f.Activate();f.TopMost=false;h=f.Handle;var n=new Note{BackColor=Color.Lime,FormBorderStyle=FormBorderStyle.None,ShowInTaskbar=false,StartPosition=FormStartPosition.Manual,Bounds=new Rectangle(b.Width*2/5,b.Height/4,b.Width/8,b.Height/2)};n.Show();Application.Run(f);});ui.SetApartmentState(ApartmentState.STA);ui.Start();Thread.Sleep(2500);
 Console.WriteLine("minimize");Film(a[1]+"-down.png",bar,h);Thread.Sleep(500);Console.WriteLine("minimized: "+IsIconic(h));
 Console.WriteLine("restore");Film(a[1]+"-up.png",bar,h);Thread.Sleep(500);Console.WriteLine("open again: "+!IsIconic(h));if(a.Length>2){SetForegroundWindow(h);Thread.Sleep(300);Console.WriteLine("in front: "+(GetForegroundWindow()==h));if(GetForegroundWindow()==h){
  Console.WriteLine("Windows+Down");Film(a[1]+"-key.png",()=>Win(0x28));Thread.Sleep(500);Console.WriteLine("minimized: "+IsIconic(h));PostMessageW(bar,0x8000+99,h,IntPtr.Zero);Thread.Sleep(1200);
  var before=Down();Console.WriteLine("Windows+D");Film(a[1]+"-desk.png",()=>Win(0x44));Thread.Sleep(500);Console.WriteLine("minimized: "+IsIconic(h)+", others "+(Down().Count-before.Count-1));
  Console.WriteLine("Windows+D again");Film(a[1]+"-back.png",()=>Win(0x44));Thread.Sleep(1500);Console.WriteLine("open again: "+!IsIconic(h)+", left minimized: "+Down().FindAll(w=>!before.Contains(w)).Count);}}
 PostMessageW(h,16,IntPtr.Zero,IntPtr.Zero);ui.Join(3000);Environment.Exit(0);}}'
for($i=0;$i -lt 3;$i++){try{& $film ([W]::Input()) "$out\covered" $(if($Keys){"keys"});break}catch{Start-Sleep 5}}
"errors: $(Get-Content "$out\err.txt" -Raw)"
StopBar
