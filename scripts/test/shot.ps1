param($out,[int]$x=0,[int]$y=1400,[int]$w=2560,[int]$h=200)
Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public class D{[DllImport("user32.dll")]public static extern bool SetProcessDpiAwarenessContext(System.IntPtr c);}'
[void][D]::SetProcessDpiAwarenessContext([IntPtr](-4))
Add-Type -AssemblyName System.Drawing
$b=New-Object Drawing.Bitmap $w,$h; $g=[Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($x,$y,0,0,$b.Size); $b.Save($out)
