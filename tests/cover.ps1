param([Parameter(Mandatory)][string]$Exe,[string]$OutputPath="qa-local")
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class CoverTest {
 [DllImport("api-ms-win-core-realtime-l1-1-1.dll")] public static extern void QueryUnbiasedInterruptTimePrecise(out long t);
 public static long Now(){long t;QueryUnbiasedInterruptTimePrecise(out t);return t/10000;}
 public delegate bool EnumWindowsProc(IntPtr h,IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc cb,IntPtr l);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h,System.Text.StringBuilder text,int cap);
 public static IntPtr OwnWindow(uint pid) {
  IntPtr result=IntPtr.Zero;
  EnumWindows(delegate(IntPtr h,IntPtr l) {
   uint owner; GetWindowThreadProcessId(h,out owner);
   if(owner!=pid)return true;
   var name=new System.Text.StringBuilder(100);
   GetClassName(h,name,name.Capacity);
   if(name.ToString()!="CarbonClockBreak")return true;
   result=h; return false;
  },IntPtr.Zero);
  return result;
 }
 [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd,IntPtr dc,uint flags);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint id);
 [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
}
'@
New-Item -ItemType Directory -Force -Path $OutputPath | Out-Null
foreach($case in @('hidden','visible','escape','disconnect','cancelmode-mouse','cancelmode-escape','deactivate-escape','repeat-after-deactivate','system-keyup','display-change','time-change')){
 $info=[Diagnostics.ProcessStartInfo]::new((Resolve-Path $Exe).Path,'--cover')
 $info.UseShellExecute=$false
 $info.CreateNoWindow=$true
 $info.RedirectStandardInput=$true
 $process=[Diagnostics.Process]::Start($info)
 try {
  $keep=@('cancelmode-mouse','cancelmode-escape','deactivate-escape','repeat-after-deactivate','system-keyup')
  $deadline=[CoverTest]::Now()+$(if($case -eq 'escape'){6500}elseif($case -in $keep){5300}else{2700})
  $hide=if($case -in @('visible','cancelmode-mouse')){0}else{$deadline}
  $process.StandardInput.WriteLine((@{test=$true;ru=$true;dark=$true;eye=$true;until=$deadline;hide=$hide}|ConvertTo-Json -Compress))
  $h=[IntPtr]::Zero
  for($i=0;$i -lt 35 -and $h -eq [IntPtr]::Zero;$i++){
   Start-Sleep -Milliseconds 35
   $h=[CoverTest]::OwnWindow([uint32]$process.Id)
  }
  [uint32]$owner=0
  [void][CoverTest]::GetWindowThreadProcessId($h,[ref]$owner)
  if($h -eq [IntPtr]::Zero -or $owner -ne $process.Id){throw 'No isolated test window'}
  $process.StandardInput.WriteLine('.')
  if($case -eq 'escape'){
   foreach($reset in @(0x101,0x8)){
    [void][CoverTest]::PostMessage($h,0x100,27,0)
    Start-Sleep -Milliseconds 500
    [void][CoverTest]::PostMessage($h,$reset,27,0)
    $process.StandardInput.WriteLine('.')
    Start-Sleep -Milliseconds 100
   }
   $started=[CoverTest]::Now()
   [void][CoverTest]::PostMessage($h,0x100,27,0)
   Start-Sleep -Milliseconds 700
   $process.StandardInput.WriteLine('.')
   [void][CoverTest]::PostMessage($h,0x100,27,(1 -shl 30)) # real repeat bit
   Start-Sleep -Milliseconds 700
   $process.StandardInput.WriteLine('.')
  }
  if($case -in $keep){
   if($case -eq 'cancelmode-mouse'){
    $y=240+[int](116*[CoverTest]::GetDpiForWindow($h)/96)
    $point=($y -shl 16)+380
    [void][CoverTest]::PostMessage($h,0x201,1,$point)
    [void][CoverTest]::PostMessage($h,0x1f,0,0) # WM_CANCELMODE
    [void][CoverTest]::PostMessage($h,0x202,0,$point)
   }else{
    [void][CoverTest]::PostMessage($h,0x100,27,0)
    Start-Sleep -Milliseconds 300
    if($case -eq 'cancelmode-escape'){
     [void][CoverTest]::PostMessage($h,0x1f,0,0)
    }elseif($case -eq 'system-keyup'){
     [void][CoverTest]::PostMessage($h,0x105,27,0)
    }else{
     [void][CoverTest]::PostMessage($h,0x1c,0,0) # WM_ACTIVATEAPP(false)
    }
    if($case -eq 'repeat-after-deactivate'){
     [void][CoverTest]::PostMessage($h,0x100,27,(1 -shl 30))
    }
   }
  }
  if($case -in @('hidden','visible','escape')){
   $bmp=[System.Drawing.Bitmap]::new(760,480)
   $g=[System.Drawing.Graphics]::FromImage($bmp)
   $dc=$g.GetHdc()
   $ok=[CoverTest]::PrintWindow($h,$dc,2)
   $g.ReleaseHdc($dc)
   $g.Dispose()
   if(!$ok){throw 'PrintWindow failed'}
   $bmp.Save((Join-Path (Resolve-Path $OutputPath) "break-$case.png"),[System.Drawing.Imaging.ImageFormat]::Png)
   $bmp.Dispose()
  }
  if($case -eq "hidden" -or $case -eq "visible"){
   [void][CoverTest]::PostMessage($h,0x101,13,0)
   [void][CoverTest]::PostMessage($h,0x100,13,0)
   Start-Sleep -Milliseconds 150
   foreach($key in @(32,65,32,13,32)){
    [void][CoverTest]::PostMessage($h,0x100,$key,0)
    [void][CoverTest]::PostMessage($h,0x101,$key,0)
   }
   Start-Sleep -Milliseconds 300
   if($process.HasExited){throw 'Typing skipped rest'}
   $y=240+[int](116*[CoverTest]::GetDpiForWindow($h)/96)
   $point=($y -shl 16)+380
   [void][CoverTest]::PostMessage($h,0x202,0,$point)
   Start-Sleep -Milliseconds 80
   if($process.HasExited){throw 'Mouse release skipped rest'}
   [void][CoverTest]::PostMessage($h,0x201,1,$point)
   [void][CoverTest]::PostMessage($h,0x202,0,$point)
  }

  if($case -eq 'display-change'){[void][CoverTest]::PostMessage($h,0x007e,0,0)}
  if($case -eq 'time-change'){[void][CoverTest]::PostMessage($h,0x001e,0,0)}
  if($case -eq 'disconnect'){$process.StandardInput.Close()}
  while(!$process.WaitForExit(150) -and [CoverTest]::Now() -lt $deadline+150){
   if($case -ne 'disconnect'){try {$process.StandardInput.WriteLine('.')} catch {if(!$process.WaitForExit(300)){throw}}}
  }
  if(!$process.HasExited){throw 'Timed out'}
  if($case -eq 'escape'){
    $held=[CoverTest]::Now()-$started
    if($held -lt 3000 -or $held -gt 3450 -or $process.ExitCode -ne 3){throw "Invalid Esc duration $held"}
    Write-Output "Esc held for $held ms"
  }
  $left=$deadline-[CoverTest]::Now()
  $natural=$case -eq 'hidden' -or $case -in $keep
  if($natural -and $left -gt 100){throw "$case closed before deadline"}
  if(!$natural -and $left -lt 400){throw 'Manual close failed'}
  if($natural -and $process.ExitCode -ne 0){throw "$case natural completion failed"}
  if($case -eq "visible" -and $process.ExitCode -ne 3){throw "Manual completion code invalid"}
  if($case -in @('display-change','time-change') -and $process.ExitCode -ne 4){throw 'System change should be interruption'}
  if($case -eq "disconnect" -and $process.ExitCode -ne 5){throw "Disconnect should be failure"}
  Write-Output "$case exit=$($process.ExitCode) remaining=$left"
 }finally{
  if(!$process.HasExited){$process.StandardInput.Close();[void]$process.WaitForExit(3500)}
  $process.Dispose()
 }
}
