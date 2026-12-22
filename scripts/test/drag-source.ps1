# a window whose content can be dragged: one file
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$f=New-Object Windows.Forms.Form; $f.Text='Nguon keo'; $f.StartPosition='Manual'; $f.Bounds='200,130,900,560'; $f.BackColor='Gray'
$f.add_MouseMove({param($s,$e) if($e.Button -eq 'Left'){$c=New-Object Collections.Specialized.StringCollection;[void]$c.Add((Resolve-Path "$PSScriptRoot\..\..\target\test\dropped file.txt").Path);$o=New-Object Windows.Forms.DataObject;$o.SetFileDropList($c);$x=$f.DoDragDrop($o,'Copy,Link'); Add-Content "$PSScriptRoot\..\..\target\test\args.txt" "source told: $x"}})
$t=New-Object Windows.Forms.Timer;$t.Interval=40000;$t.add_Tick({$f.Close()});$t.Start(); [void]$f.ShowDialog()
