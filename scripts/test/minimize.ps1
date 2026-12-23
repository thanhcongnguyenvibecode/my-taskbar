# Where does a window fly when it is minimized and restored? Films a red window over a grey one and prints its bounding
# box over time: the boxes must close in on its icon on the bar without jumping back. The bar must be running.
# Presses the real minimize button: takes the mouse for 0.2 s, so only while nobody uses the PC.
# -Blind: do not film, which slows everything down; for timing.
param($exe,[switch]$Blind)
. "$PSScriptRoot\lib.ps1"
if((& "$PSScriptRoot\idle.ps1") -lt 5000){throw "somebody is using the mouse, try again later"}
if($exe){StopRunning; StartBar $exe}
# An exe of its own, so that the window gets an icon of its own.
$film="$out\film.exe"; Remove-Item $film -EA 0
Add-Type -OutputAssembly $film -OutputType ConsoleApplication -ReferencedAssemblies System.Windows.Forms,System.Drawing -TypeDefinition 'using System;using System.Drawing;using System.Drawing.Imaging;using System.Collections.Generic;using System.Diagnostics;using System.Windows.Forms;using System.Runtime.InteropServices;
public class Film{
[DllImport("user32.dll")]static extern bool ShowWindowAsync(IntPtr h,int c);
[DllImport("gdi32.dll")]static extern bool StretchBlt(IntPtr d,int x,int y,int w,int h,IntPtr s,int a,int b,int c,int e,int r);
static void Pump(int ms){var t=Stopwatch.StartNew();while(t.ElapsedMilliseconds<ms){Application.DoEvents();System.Threading.Thread.Sleep(5);}}
[DllImport("user32.dll")]static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")]static extern bool IsIconic(IntPtr h);
static int[] Before;static int lastX;static bool blind;static int Icon=1272;static string Dir=AppDomain.CurrentDomain.BaseDirectory+"film-";static IntPtr bar;static int barX;
[StructLayout(LayoutKind.Sequential)]struct R{public int l,t,r,b;}[DllImport("user32.dll")]static extern bool GetWindowRect(IntPtr h,out R r);
[DllImport("user32.dll")]static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]static extern bool GetCursorPos(out Point p);
[DllImport("user32.dll")]static extern void mouse_event(uint f,int x,int y,int d,IntPtr e);[DllImport("user32.dll")]static extern uint GetDpiForWindow(IntPtr h);
static void Button(IntPtr w){R q;GetWindowRect(w,out q);float s=GetDpiForWindow(w)/96f;var t=new System.Threading.Thread(()=>{Point was;GetCursorPos(out was);SetCursorPos(q.r-(int)(122*s),q.t+(int)(14*s));System.Threading.Thread.Sleep(30);mouse_event(2,0,0,0,IntPtr.Zero);System.Threading.Thread.Sleep(80);mouse_event(4,0,0,0,IntPtr.Zero);System.Threading.Thread.Sleep(30);SetCursorPos(was.X,was.Y);});t.Start();}
static void Click(){R q;GetWindowRect(bar,out q);barX=q.l;IntPtr l=(IntPtr)((lastX-barX)|(30<<16));PostMessageW(bar,0x200,IntPtr.Zero,l);PostMessageW(bar,0x202,IntPtr.Zero,l);}
static int[] Pixels(Bitmap p){var l=p.LockBits(new Rectangle(0,0,p.Width,p.Height),ImageLockMode.ReadOnly,PixelFormat.Format32bppRgb);var px=new int[p.Width*p.Height];Marshal.Copy(l.Scan0,px,0,px.Length);p.UnlockBits(l);return px;}
static void Shoot(string name,IntPtr f,int cmd,List<string> o){
 var b=Screen.PrimaryScreen.Bounds;int k=4,w=b.Width/k,h=b.Height/k;var pics=new List<Bitmap>();var at=new List<long>();
 var t=Stopwatch.StartNew();if(cmd==0)Click();else if(cmd==-1)Button(f);else ShowWindowAsync(f,cmd);
 if(blind&&name!=null){System.Threading.Thread.Sleep(700);if(cmd==-1){R q;GetWindowRect(bar,out q);lastX=Icon;}o.Add(name);return;}
 using(var s=Graphics.FromHwnd(IntPtr.Zero))while(t.ElapsedMilliseconds<(name==null?1:700)){var p=new Bitmap(w,h,PixelFormat.Format32bppRgb);using(var g=Graphics.FromImage(p)){var d=g.GetHdc();var c=s.GetHdc();at.Add(t.ElapsedMilliseconds);StretchBlt(d,0,0,w,h,c,0,0,b.Width,b.Height,0xCC0020);s.ReleaseHdc(c);g.ReleaseHdc(d);}pics.Add(p);}
 if(name==null){Before=Pixels(pics[0]);return;}
 int z=2,m=0;using(var sheet=new Bitmap(4*w/z,4*h/z)){using(var g=Graphics.FromImage(sheet))foreach(var p in pics)if(m<16){g.DrawImage(p,m%4*w/z,m/4*h/z,w/z,h/z);m++;}sheet.Save(Dir+name.Replace(",","").Replace(" ","-")+".png");}
 o.Add(name);int n=0;foreach(var p in pics){var px=Pixels(p);
  int x0=w,y0=h,x1=-1,y1=-1;for(int i=w*30;i<px.Length;i++){int r=px[i]>>16&255,g=px[i]>>8&255,u=px[i]&255;int q=Before[i];if(r-g-((q>>16&255)-(q>>8&255))>25&&r-u-((q>>16&255)-(q&255))>25){int x=i%w,y=i/w;if(x<x0)x0=x;if(x>x1)x1=x;if(y<y0)y0=y;if(y>y1)y1=y;}}
  if(x1>=0&&cmd==-1)lastX=(x0+x1+1)*k/2;
  o.Add(at[n++]+" ms  "+(x1<0?"-":String.Format("x {0}..{1}  y {2}..{3}",x0*k,(x1+1)*k,y0*k,(y1+1)*k)));p.Dispose();}
}
[DllImport("user32.dll")]static extern bool SetProcessDpiAwarenessContext(IntPtr c);
public static void Main(string[] a){SetProcessDpiAwarenessContext((IntPtr)(-4));blind=a.Length>2;foreach(var l in Run((IntPtr)long.Parse(a[0]),int.Parse(a[1])))Console.WriteLine(l);}
static Form back,f;
// The windows live on a thread of their own: it stands still while Windows asks the bar, and the camera must not.
static string[] Run(IntPtr h,int x){bar=h;barX=x;var o=new List<string>();var b=Screen.PrimaryScreen.Bounds;IntPtr w=IntPtr.Zero,g=IntPtr.Zero;
 var ui=new System.Threading.Thread(()=>{back=new Form{BackColor=Color.Gray,Text="grey",ShowInTaskbar=false,TopMost=true};back.Show();back.WindowState=FormWindowState.Maximized;g=back.Handle;Pump(700);
  f=new Form{BackColor=Color.Red,Text="minimize test",TopMost=true,StartPosition=FormStartPosition.Manual,Bounds=new Rectangle(b.Width/5,b.Height/8,b.Width/2,b.Height/2)};for(int i=0;i<8;i++)f.Controls.Add(new Label{Text="Line "+i+" of the test window",ForeColor=Color.White,Font=new Font("Segoe UI",30),AutoSize=true,Location=new Point(40,30+i*90)});f.Show();f.Activate();f.TopMost=false;back.TopMost=false;f.BringToFront();w=f.Handle;Application.Run(f);});
 ui.SetApartmentState(System.Threading.ApartmentState.STA);ui.Start();
 while(g==IntPtr.Zero)System.Threading.Thread.Sleep(5);System.Threading.Thread.Sleep(400);Shoot(null,g,5,o);
 while(w==IntPtr.Zero)System.Threading.Thread.Sleep(5);System.Threading.Thread.Sleep(900);
 Shoot("minimize button",w,-1,o);System.Threading.Thread.Sleep(300);Shoot("click on the bar, minimized",w,0,o);System.Threading.Thread.Sleep(300);o.Add("open again: "+!IsIconic(w));
 Shoot("click on the bar, open",w,0,o);System.Threading.Thread.Sleep(300);o.Add("minimized: "+IsIconic(w));PostMessageW(w,16,IntPtr.Zero,IntPtr.Zero);ui.Join(3000);return o.ToArray();}}'
$r=Rect; & $film ([W]::Input()) $r.l $(if($Blind){"blind"}); $r=Rect; "bar: x $($r.l)..$($r.r)  y $($r.t)..$($r.b)"
