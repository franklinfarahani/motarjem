#requires -Version 7.3
# Run with pwsh after cargo build --release. Set MOTARJEM_SAMPLE to also check seeking.
using namespace System.Windows.Automation
param([string]$Executable = "$PSScriptRoot\..\target\release\motarjem.exe", [int]$CaptionProcessId)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms

# Process.MainWindowHandle excludes hidden windows. Match the GPUI window by PID.
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class StudioWindow {
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", SetLastError = true)]
    static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int height, uint flags);
    public static void ShowOffscreen(IntPtr h, bool compact) {
        const uint NoZOrder = 0x0004, NoActivate = 0x0010, Show = 0x0040;
        if (!SetWindowPos(h, IntPtr.Zero, -30000, 0, compact ? 950 : 1100, compact ? 620 : 780, NoZOrder | NoActivate | Show))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool PostMessage(IntPtr h, int msg, int key, int data);
    [StructLayout(LayoutKind.Sequential)]
    struct Point { public int X, Y; }
    [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr h, ref Point point);
    public static int PressAndMove(IntPtr h, int from, int to, int y) {
        var point = new Point { X = from, Y = y };
        if (!ScreenToClient(h, ref point)) throw new InvalidOperationException("No client coordinates");
        int start = point.X | (point.Y << 16);
        int end = (point.X + to - from) | (point.Y << 16);
        PostMessage(h, 0x200, 0, start); // Send pointer events only to the test window.
        PostMessage(h, 0x201, 1, start);
        PostMessage(h, 0x200, 1, end);
        return end;
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    public static IntPtr Find(int id) {
        IntPtr h = IntPtr.Zero;
        while ((h = FindWindowEx(IntPtr.Zero, h, "Zed::Window", null)) != IntPtr.Zero) {
            GetWindowThreadProcessId(h, out uint pid);
            if (pid == id) return h;
        }
        return IntPtr.Zero;
    }
}
'@

function Wait-Control([string]$Name) {
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    $condition = [PropertyCondition]::new([AutomationElement]::NameProperty, $Name)
    do {
        if ($app.HasExited) { throw "Motarjem exited with $($app.ExitCode)" }
        # GPUI can apply its startup placement after the HWND is created.
        # A hidden window may still expose its first frame but cannot repaint.
        if (![StudioWindow]::IsWindowVisible($h)) {
            [StudioWindow]::ShowOffscreen($h, $compact)
            Start-Sleep -Milliseconds 50
            continue
        }
        $window = [AutomationElement]::FromHandle($h)
        $item = $window.FindFirst([TreeScope]::Descendants, $condition)
        if ($item -and $item.Current.IsEnabled) { return $item }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Missing or disabled UI Automation control '$Name' on window $h"
}

function Invoke-Control([string]$Name) {
    $item = Wait-Control $Name
    $item.GetCurrentPattern([InvokePattern]::Pattern).Invoke()
}

function Toggle-Control([string]$Name) {
    $item = Wait-Control $Name
    $item.GetCurrentPattern([TogglePattern]::Pattern).Toggle()
}

function Test-Setup {
    $heading = Wait-Control 'Spoken language'
    if ($heading.Current.BoundingRectangle.Top -lt $open.Current.BoundingRectangle.Bottom) {
        throw 'Setup opened scrolled past the spoken language heading'
    }
    $null = Wait-Control 'MADLAD-400 3B • Natural'
    Toggle-Control 'Show download details'
    $null = Wait-Control 'Hide download details'
    $window = [AutomationElement]::FromHandle($h)
    $packages = $window.FindAll([TreeScope]::Descendants, [Condition]::TrueCondition) |
        ForEach-Object { $_.Current.Name }
    foreach ($role in 'Caption tool', 'Speech to text', 'Translation') {
        if (!($packages -like "* • $role • *")) { throw "Missing download role $role" }
    }
    Toggle-Control 'Balanced'
    $null = Wait-Control 'Whisper Base  •  M2M100 418M'
    Toggle-Control 'English'
    $english = (Wait-Control 'English').GetCurrentPattern([TogglePattern]::Pattern)
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while ($english.Current.ToggleState -ne [ToggleState]::On) {
        if ([DateTime]::UtcNow -ge $deadline) { throw 'Spoken English was not selected' }
        Start-Sleep -Milliseconds 50
    }
    Toggle-Control 'Lightweight'
    $null = Wait-Control 'Whisper Tiny.en  •  Argos EN → FA'
    $null = Wait-Control 'Argos EN → FA • Formal'
    $null = Wait-Control 'Motarjem translates English speech into Farsi captions.'
    Toggle-Control 'Balanced'
    $null = Wait-Control 'Whisper Base.en  •  Marian EN → FA'
    $null = Wait-Control 'Marian EN → FA • Conversational'
    Invoke-Control 'فارسی'
    $null = Wait-Control 'Marian EN → FA • محاوره‌ای'
    Invoke-Control 'English'
    Toggle-Control 'Auto-detect'
    $null = Wait-Control 'Whisper Base  •  M2M100 418M'
    $null = Wait-Control 'M2M100 418M • Formal'
    Toggle-Control 'Farsi'
    $null = Wait-Control 'No translation needed for Farsi speech.'
    Toggle-Control 'Lightweight'
    $null = Wait-Control 'Vosk Persian Small'
    $null = Wait-Control 'This model creates Farsi captions without punctuation.'
    Toggle-Control 'Balanced'
    $null = Wait-Control 'Taraneh Base'
    Toggle-Control 'High quality'
    $null = Wait-Control 'Whisper Turbo Persian'
    $packages = $window.FindAll([TreeScope]::Descendants, [Condition]::TrueCondition)
    if ($packages | Where-Object { $_.Current.Name -like '* • Translation • *' -or $_.Current.AutomationId -like '*tone-*' }) {
        throw 'Farsi speech still lists a translator'
    }
    Invoke-Control 'فارسی'
    Toggle-Control 'پنهان کردن جزئیات دانلود'
    $null = Wait-Control 'نمایش جزئیات دانلود'
    Invoke-Control 'English'
}

function Wait-Focus([AutomationElement]$Item) {
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while (!$Item.Current.HasKeyboardFocus) {
        if ([DateTime]::UtcNow -ge $deadline) { throw "Focus missing on $($Item.Current.Name)" }
        Start-Sleep -Milliseconds 50
    }
}

function Wait-RangeValue([double]$Target) {
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while ([Math]::Abs($range.Current.Value - $Target) -gt 0.01) {
        if ([DateTime]::UtcNow -ge $deadline) { throw "Expected slider value $Target, got $($range.Current.Value)" }
        Start-Sleep -Milliseconds 100
    }
}

function Wait-HexColor([ValuePattern]$Field, [string]$Expected) {
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while ($Field.Current.Value -ne $Expected) {
        if ([DateTime]::UtcNow -ge $deadline) { throw "Expected $Expected, got $($Field.Current.Value)" }
        Start-Sleep -Milliseconds 50
    }
}

# The native rendering test provides a sample with a caption, a blank cue and a gap.
if ($CaptionProcessId) {
    $app = [Diagnostics.Process]::GetProcessById($CaptionProcessId)
    $h = [StudioWindow]::Find($app.Id)
    $compact = $true
    [StudioWindow]::ShowOffscreen($h, $compact)
    $seek = (Wait-Control 'Playback position').GetCurrentPattern([RangeValuePattern]::Pattern)
    $null = Wait-Control 'Bold'
    foreach ($adjustment in @(@('Stroke width', 0, 6), @('Drop shadow', 8, 3))) {
        $range = (Wait-Control $adjustment[0]).GetCurrentPattern([RangeValuePattern]::Pattern)
        foreach ($value in $adjustment[1..2]) {
            $range.SetValue($value)
            Wait-RangeValue $value
        }
    }
    $range = $seek
    foreach ($target in ($seek.Current.Maximum / 2), $seek.Current.Maximum) {
        $seek.SetValue($target)
        Wait-RangeValue $target
        $window = [AutomationElement]::FromHandle($h)
        foreach ($name in 'Bold', 'Caption color', 'Drop shadow', 'Top', 'Reset position for all captions') {
            $condition = [PropertyCondition]::new([AutomationElement]::NameProperty, $name)
            $control = $window.FindFirst([TreeScope]::Descendants, $condition)
            if (!$control -or $control.Current.IsEnabled) { throw "Expected disabled '$name' at $target" }
        }
    }
    $seek.SetValue(0)
    $null = Wait-Control 'Reset position for all captions'
    Toggle-Control 'Caption color'
    $hex = (Wait-Control 'Hex color').GetCurrentPattern([ValuePattern]::Pattern)
    $hex.SetValue('#25BD97')
    Wait-HexColor $hex '#25BD97'
    Toggle-Control 'Gold'
    Wait-HexColor $hex '#FFDE45'
    Toggle-Control 'Mint'
    Wait-HexColor $hex '#60DFCD'
    Toggle-Control 'Caption color'
    Toggle-Control 'Cinema Box'
    Wait-HexColor $hex '#FFFFFF'
    $range = (Wait-Control 'Box opacity').GetCurrentPattern([RangeValuePattern]::Pattern)
    if ($range.Current.Value -ne 82) { throw 'Cinema Box did not apply its opacity' }
    $range.SetValue(55)
    Wait-RangeValue 55
    $effect = (Wait-Control 'Effect hex color').GetCurrentPattern([ValuePattern]::Pattern)
    $effect.SetValue('#125469')
    Wait-HexColor $effect '#125469'
    Toggle-Control 'Gold Pop'
    Wait-HexColor $hex '#FFDE45'
    Wait-HexColor $effect '#0B0A10'
    $range = (Wait-Control 'Stroke width').GetCurrentPattern([RangeValuePattern]::Pattern)
    Wait-RangeValue 8
    Toggle-Control 'Minimal'
    $range = (Wait-Control 'Drop shadow').GetCurrentPattern([RangeValuePattern]::Pattern)
    Wait-RangeValue 5
    Toggle-Control 'Outline'
    $range = (Wait-Control 'Stroke width').GetCurrentPattern([RangeValuePattern]::Pattern)
    Wait-RangeValue 8
    $range = (Wait-Control 'Drop shadow').GetCurrentPattern([RangeValuePattern]::Pattern)
    Toggle-Control 'Classic'
    Wait-RangeValue 3
    Invoke-Control 'Larger text'
    $null = Wait-Control '129'
    Toggle-Control 'Bold'
    Toggle-Control 'Italic'
    Toggle-Control 'Persian numerals (۱۲۳)'
    Toggle-Control 'Align left'
    $width = Wait-Control 'Max line width'
    $range = $width.GetCurrentPattern([RangeValuePattern]::Pattern)
    $width.SetFocus()
    Wait-Focus $width
    foreach ($key in 36, 39, 35) {
        $null = [StudioWindow]::PostMessage($h, 256, $key, 1)
        $null = [StudioWindow]::PostMessage($h, 257, $key, -1073741823)
        Wait-RangeValue (@{36 = 45; 39 = 46; 35 = 92}[$key])
    }
    $range.SetValue(48)
    Wait-RangeValue 48
    Invoke-Control 'Reset position for all captions'
    Wait-RangeValue 80
    Invoke-Control 'فارسی'
    $null = Wait-Control 'پیش‌تنظیم‌ها'
    Toggle-Control 'کادر تیره'
    $null = Wait-Control 'شفافیت کادر'
    Toggle-Control 'اعداد فارسی (۱۲۳)'
    Toggle-Control 'راست‌چین'
    Invoke-Control 'English'
    $null = Wait-Control 'Align right'
    return
}

function Test-Studio([string]$Video, [switch]$Invalid) {
    $compact = $Video -and !$Invalid
    $start = [Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Executable).Path)
    $start.UseShellExecute = $false
    $start.WindowStyle = 'Hidden'
    $start.Environment['LOCALAPPDATA'] = $profileDir.FullName
    if ($Video) { $start.ArgumentList.Add((Resolve-Path -LiteralPath $Video).Path) }
    $app = [Diagnostics.Process]::Start($start)
    try {
        # GPUI only repaints visible windows. Keep the test offscreen without activating it.
        $deadline = [DateTime]::UtcNow.AddSeconds(12)
        do {
            if ($app.HasExited -or [DateTime]::UtcNow -ge $deadline) { throw 'No GPUI window' }
            Start-Sleep -Milliseconds 100
            $h = [StudioWindow]::Find($app.Id)
        } while ($h -eq [IntPtr]::Zero)
        [StudioWindow]::ShowOffscreen($h, $compact)
        $open = Wait-Control 'Open video'
        $null = $open.GetCurrentPattern([InvokePattern]::Pattern)
        if ($Invalid) {
            $null = Wait-Control 'Choose another video'
            $null = Wait-Control 'Details'
            Invoke-Control 'فارسی'
            $null = Wait-Control 'انتخاب ویدیوی دیگر'
            $null = Wait-Control 'ویدیو باز نشد. بررسی کنید که روی این رایانه پخش می‌شود.'
            $null = Wait-Control 'جزئیات'
            Invoke-Control 'English'
            $null = Wait-Control 'Details'
        } elseif ($Video) {
            $slider = Wait-Control 'Playback position'
            $range = $slider.GetCurrentPattern([RangeValuePattern]::Pattern)
            $target = $range.Current.Maximum / 2
            if ($target -le 0) { throw 'The seek range is empty' }
            # Focus through UIA, then verify that real Tab presses move the same focus.
            $open.SetFocus()
            Wait-Focus $open
            $order = @('فارسی', 'Downloads', 'Playback position')
            if (![System.Windows.Forms.SystemInformation]::HighContrast) {
                $order = @('Light mode') + $order
            }
            foreach ($name in $order) {
                $next = Wait-Control $name
                # Tab scan code 0x0F, including the previous state and release bits on keyup.
                $null = [StudioWindow]::PostMessage($h, 256, 9, 0x000F0001)
                $null = [StudioWindow]::PostMessage($h, 257, 9, 0xC00F0001)
                Wait-Focus $next
            }
            $range.SetValue($target)
            Wait-RangeValue $target
            $bounds = $slider.Current.BoundingRectangle
            $middle = $bounds.Left + $bounds.Width / 2
            $y = $bounds.Top + $bounds.Height / 2
            # The thumb and reported time should follow the pointer before release.
            $end = [StudioWindow]::PressAndMove($h, $middle, $bounds.Right - 1, $y)
            Wait-RangeValue $range.Current.Maximum
            $null = [StudioWindow]::PostMessage($h, 0x202, 0, $end)
            $start = [StudioWindow]::PressAndMove($h, $bounds.Left + 1, $bounds.Left + 1, $y)
            $null = [StudioWindow]::PostMessage($h, 0x202, 0, $start)
            Wait-RangeValue 0
            Wait-Focus $slider
            # Send Home, Right and End to this window only.
            foreach ($key in 36, 39, 35) {
                $null = [StudioWindow]::PostMessage($h, 256, $key, 1)
                $null = [StudioWindow]::PostMessage($h, 257, $key, -1073741823)
                $maximum = $range.Current.Maximum
                Wait-RangeValue (@{36 = 0; 39 = [Math]::Min(1.0, $maximum); 35 = $maximum}[$key])
            }
            $window = [AutomationElement]::FromHandle($h)
            foreach ($name in 'Presets', 'Caption color', 'Drop shadow', 'Reset position for all captions') {
                $condition = [PropertyCondition]::new([AutomationElement]::NameProperty, $name)
                if ($window.FindFirst([TreeScope]::Descendants, $condition)) {
                    throw "Unexpected sidebar control '$name' before captions are loaded"
                }
            }
            if ($hasSystemTools -and (& ffprobe.exe -v error -select_streams a:0 -show_entries stream=index -of csv=p=0 $Video)) {
                Test-Setup
            }
        } else {
            $null = Wait-Control 'Add Farsi captions'
            $prompt = Wait-Control 'Drag and drop a video here to get started.'
            $formats = Wait-Control 'MP4, MOV, MKV, WebM, M4V, AVI, MTS'
            if ($prompt.Current.BoundingRectangle.Bottom -gt $open.Current.BoundingRectangle.Top -or
                $open.Current.BoundingRectangle.Bottom -gt $formats.Current.BoundingRectangle.Top) {
                throw 'Expected the Open video button between the instructions and formats'
            }
            $open.SetFocus()
            Wait-Focus $open
            if (![System.Windows.Forms.SystemInformation]::HighContrast) {
                Toggle-Control 'Light mode'
                $mode = (Wait-Control 'Light mode').GetCurrentPattern([TogglePattern]::Pattern)
                $deadline = [DateTime]::UtcNow.AddSeconds(5)
                while ($mode.Current.ToggleState -ne [ToggleState]::On) {
                    if ([DateTime]::UtcNow -ge $deadline) { throw 'Light mode did not turn on' }
                    Start-Sleep -Milliseconds 50
                }
            }
            Invoke-Control 'Downloads'
            $filter = Wait-Control 'Installed only'
            $heading = Wait-Control 'Speech to text'
            if ($heading.Current.BoundingRectangle.Top -lt $filter.Current.BoundingRectangle.Bottom) {
                throw 'Downloads opened scrolled past the first heading'
            }
            foreach ($model in 'Whisper Small', 'Whisper Base.en', 'Vosk Persian Small', 'Taraneh Base',
                               'Marian EN → FA', 'HPLT + OPUS', 'M2M100 418M') {
                $null = Wait-Control "Import folder • $model"
            }
            $null = Wait-Control 'Import file • Argos EN → FA'
            foreach ($label in 'MADLAD-400 3B • Natural', 'Marian EN → FA • Conversational',
                                'HPLT + OPUS • Standard', 'M2M100 418M • Formal', 'Argos EN → FA • Formal') {
                $null = Wait-Control $label
            }
            Toggle-Control 'Installed only'
            $null = Wait-Control 'Nothing installed here yet. Turn off “Installed only” to see downloads.'
            $search = (Wait-Control 'Search downloads').GetCurrentPattern([ValuePattern]::Pattern)
            $search.SetValue('Whisper')
            $null = Wait-Control 'No installed items match. Turn off “Installed only” to see results.'
            $search.SetValue('no-such-model')
            $null = Wait-Control 'No matches. Try a different search.'
            Invoke-Control 'فارسی'
            $null = Wait-Control 'نتیجه‌ای پیدا نشد. عبارت دیگری جستجو کنید.'
            Toggle-Control 'فقط نصب‌شده‌ها'
            Invoke-Control 'پاک کردن جستجو'
            $null = Wait-Control 'گفتار به متن'
            $field = Wait-Control 'جستجوی دانلودها'
            Wait-Focus $field
            $search = $field.GetCurrentPattern([ValuePattern]::Pattern)
            foreach ($ch in 'محاوره‌ای'.ToCharArray()) {
                if (![StudioWindow]::PostMessage($h, 0x102, [int]$ch, 1)) { throw 'WM_CHAR failed' }
            }
            $deadline = [DateTime]::UtcNow.AddSeconds(5)
            while (![string]::Equals($search.Current.Value, 'محاوره‌ای', [StringComparison]::Ordinal)) {
                if ([DateTime]::UtcNow -ge $deadline) { throw "Unexpected search text '$($search.Current.Value)'" }
                Start-Sleep -Milliseconds 50
            }
            $null = Wait-Control 'Marian EN → FA • محاوره‌ای'
            Invoke-Control 'English'
            $null = Wait-Control 'No matches. Try a different search.'
            $search = (Wait-Control 'Search downloads').GetCurrentPattern([ValuePattern]::Pattern)
            $search.SetValue('conversational')
            $null = Wait-Control 'Marian EN → FA • Conversational'
            Toggle-Control 'Fonts'
            $null = Wait-Control 'Installed fonts'
            $null = Wait-Control 'Available fonts'
            $null = Wait-Control 'Noto Sans Arabic • Selected • Built in'
            if ($hasSystemTools) {
                # Model a previous install in the isolated UI test profile.
                $legacy = Join-Path $profileDir.FullName 'Motarjem/v2/python'
                $null = [IO.Directory]::CreateDirectory("$legacy/Lib/site-packages")
                [IO.File]::WriteAllText("$legacy/.complete", 'v2')
                [IO.File]::WriteAllText("$legacy/python312._pth", "python312.zip`n.`nLib\site-packages`nimport site`n")
                foreach ($file in 'python.exe', 'python312.dll', 'python312.zip', 'python.cat', '_ssl.pyd') {
                    [IO.File]::WriteAllText("$legacy/$file", 'fixture')
                }
                Toggle-Control 'Tools'
                $null = Wait-Control 'Remove folder • Old Python runtime'
                $label = Wait-Control 'FFmpeg • Installed • System'
                if ($label.Current.ControlType -ne [ControlType]::Text) { throw 'Expected a read-only tool label' }
                Invoke-Control 'فارسی'
                $null = Wait-Control 'FFmpeg • نصب شده • سیستم'
                Invoke-Control 'English'
                $null = Wait-Control 'FFmpeg • Installed • System'
            }
            Invoke-Control 'Back to editor'
            Invoke-Control 'فارسی'
            $null = Wait-Control 'باز کردن ویدیو'
            $null = Wait-Control 'برای شروع، ویدیو را اینجا بکشید و رها کنید.'
            Invoke-Control 'English'
            $null = Wait-Control 'Open video'
        }
    } finally {
        if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
        $app.Dispose()
    }
}

$hasSystemTools = (Get-Command ffprobe.exe -ErrorAction Ignore) -and (Get-Command ffmpeg.exe -ErrorAction Ignore)
$profileDir = [IO.Directory]::CreateTempSubdirectory('motarjem-uia-')
try {
    Test-Studio
    if ($hasSystemTools) {
        $badClip = Join-Path $profileDir.FullName 'unreadable.mp4'
        Set-Content -LiteralPath $badClip -Value 'invalid media'
        Test-Studio $badClip -Invalid
    }
    if ($env:MOTARJEM_SAMPLE) {
        # Exercise first layout at minimum window size with a saved high zoom.
        $prefs = Join-Path $profileDir.FullName 'Motarjem\v2\preferences.json'
        Set-Content -LiteralPath $prefs -Value '{"zoom":150}'
        Test-Studio $env:MOTARJEM_SAMPLE
    }
    Write-Output 'Windows UI Automation checks passed.'
} finally {
    if ($profileDir.Parent.FullName -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        $profileDir.Name.StartsWith('motarjem-uia-')) {
        Remove-Item -LiteralPath $profileDir.FullName -Recurse -Force
    }
}
