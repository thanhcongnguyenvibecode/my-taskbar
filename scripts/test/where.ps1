# Where the private memory of the running bar is: by kind and size of region, by thread stacks and by module. Only looks.
param([int]$Id=0)
Add-Type -TypeDefinition 'using System;using System.Collections.Generic;using System.Linq;using System.Runtime.InteropServices;public class VM{
[StructLayout(LayoutKind.Sequential)]struct M{public IntPtr b,ab;public uint ap,pad;public IntPtr size;public uint state,prot,type,pad2;}
[DllImport("kernel32.dll")]static extern IntPtr OpenProcess(uint a,bool i,int p);
[DllImport("kernel32.dll")]static extern IntPtr VirtualQueryEx(IntPtr h,IntPtr a,out M m,IntPtr n);
[DllImport("psapi.dll",CharSet=CharSet.Unicode)]static extern uint GetMappedFileNameW(IntPtr h,IntPtr a,System.Text.StringBuilder s,uint n);
public static string Look(int pid){var h=OpenProcess(0x410,false,pid);if(h==IntPtr.Zero)return "no access";long a=0;M m;
var priv=new Dictionary<long,long[]>();var stack=new HashSet<long>();var img=new Dictionary<string,long>();
while(VirtualQueryEx(h,(IntPtr)a,out m,(IntPtr)Marshal.SizeOf(typeof(M)))!=IntPtr.Zero){long s=(long)m.size;
 if(m.state==0x1000){long ab=(long)m.ab;
  if(m.type==0x20000){if(!priv.ContainsKey(ab))priv[ab]=new long[2];priv[ab][0]+=s;priv[ab][1]=m.prot;if((m.prot&0x100)!=0)stack.Add(ab);}
  if(m.type==0x1000000&&(m.prot&0xCC)!=0){var sb=new System.Text.StringBuilder(500);GetMappedFileNameW(h,m.b,sb,500);var n=sb.ToString();n=n.Substring(n.LastIndexOf((char)92)+1);long o;img.TryGetValue(n,out o);img[n]=o+s;}}
 a=(long)m.b+s;if(s==0)break;}
var r=new System.Text.StringBuilder();Func<long,string> mb=x=>(x/1048576.0).ToString("0.0");
r.AppendLine("private regions "+mb(priv.Values.Sum(v=>v[0]))+" MB in "+priv.Count+", of these stacks "+mb(priv.Where(p=>stack.Contains(p.Key)).Sum(p=>p.Value[0]))+" MB in "+stack.Count);
foreach(var g in priv.Where(p=>!stack.Contains(p.Key)).GroupBy(p=>p.Value[0]<65536?"<64K":p.Value[0]<1048576?"64K-1M":p.Value[0]<4194304?"1-4M":">4M"))r.AppendLine("  "+g.Key+": "+g.Count()+" regions, "+mb(g.Sum(p=>p.Value[0]))+" MB");
r.AppendLine("  largest: "+string.Join(" ",priv.OrderByDescending(p=>p.Value[0]).Take(24).Select(p=>mb(p.Value[0]))));
r.AppendLine("writable parts of modules "+mb(img.Values.Sum())+" MB: "+string.Join(", ",img.OrderByDescending(p=>p.Value).Take(12).Select(p=>p.Key+" "+mb(p.Value))));
return r.ToString();}}'
$p=if($Id){Get-Process -Id $Id}else{Get-Process my-taskbar|sort PrivateMemorySize64 -Desc|select -First 1}
"$($p.Path)  private {0:n1} MB, threads $($p.Threads.Count), modules $($p.Modules.Count)" -f ($p.PrivateMemorySize64/1MB)
[VM]::Look($p.Id)
"big modules: "+(($p.Modules|sort ModuleMemorySize -Desc|select -First 14|%{"$($_.ModuleName) $([math]::Round($_.ModuleMemorySize/1MB))"}) -join ', ')
