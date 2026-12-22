# RAM and CPU of the running bar (and its guard) over some seconds. Fails when their private memory is above the limit.
# The working set is shown too: it also counts pages of Windows' own DLLs that every program shares.
param([int]$Seconds = 20, [int]$LimitMB = 100)
$all = @(Get-Process my-taskbar -ErrorAction SilentlyContinue)
if (!$all) { throw 'the bar is not running' }
$cpu = ($all | Measure-Object CPU -Sum).Sum
$private = 0; $working = 0
foreach ($i in 1..$Seconds) {
    Start-Sleep 1
    $all | ForEach-Object { $_.Refresh() }
    $private = [math]::Max($private, ($all | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB)
    $working = [math]::Max($working, ($all | Measure-Object WorkingSet64 -Sum).Sum / 1MB)
}
$used = 100 * (($all | Measure-Object CPU -Sum).Sum - $cpu) / $Seconds
"processes {0}   private RAM peak {1:n1} MB   working set peak {2:n1} MB   CPU {3:n2}% of one core" -f $all.Count, $private, $working, $used
if ($private -gt $LimitMB) { "OVER the $LimitMB MB limit"; exit 1 }
"within the $LimitMB MB limit"
