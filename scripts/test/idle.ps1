# Milliseconds since the last real mouse or keyboard input: is somebody using the PC?
Add-Type 'using System;using System.Runtime.InteropServices;public class I{struct L{public uint s,t;}[DllImport("user32.dll")]static extern bool GetLastInputInfo(ref L l);public static uint Ms(){var l=new L{s=8};GetLastInputInfo(ref l);return (uint)Environment.TickCount-l.t;}}'
[I]::Ms()
