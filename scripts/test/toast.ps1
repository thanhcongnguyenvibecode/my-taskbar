param($title="Quynh Anh",$body="Toi nay 7h minh gap nhau nhe",$silent=$true,$image="")
[void][Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]
[void][Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom,ContentType=WindowsRuntime]
$x=New-Object Windows.Data.Xml.Dom.XmlDocument
$x.LoadXml("<toast launch='chat1'><visual><binding template='ToastGeneric'>$(if($image){"<image placement='hero' src='file:///$($image -replace '\\','/' -replace ' ','%20')'/>"})<text>$title</text><text>$body</text></binding></visual><actions><action content='Tra loi' arguments='r'/><action content='Bo qua' arguments='d'/></actions><audio silent='true'/></toast>")
$id='{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id).Show((New-Object Windows.UI.Notifications.ToastNotification $x))
