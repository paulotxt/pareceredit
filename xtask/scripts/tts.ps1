<#
  Synthesizes pt-BR utterances with the Windows TTS (System.Speech) and records
  where each word starts. Called by `cargo xtask fixtures`.

  -InputJson : UTF-8 JSON array of { "id": "...", "text": "..." }
  -OutDir    : receives <id>.wav and words.json
#>
param(
    [Parameter(Mandatory = $true)][string]$InputJson,
    [Parameter(Mandatory = $true)][string]$OutDir
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
Add-Type -ReferencedAssemblies System.Speech -TypeDefinition @"
using System.Collections.Generic;
using System.Speech.AudioFormat;
using System.Speech.Synthesis;

public sealed class SpokenWord {
    public string Text;
    public long StartTicks;
    public int CharPosition;
    public int CharCount;
}

public static class FixtureTts {
    // Speaks synchronously and returns the word boundaries reported by the engine.
    public static List<SpokenWord> Speak(string voice, string text, string wavPath) {
        var words = new List<SpokenWord>();
        using (var synth = new SpeechSynthesizer()) {
            synth.SelectVoice(voice);
            synth.Rate = 0;
            // 16 kHz is the engine's own rate. With any other output rate the word
            // positions come back scaled by outputRate / 16000; the caller checks
            // the positions against the audio to catch a voice that differs.
            var format = new SpeechAudioFormatInfo(16000, AudioBitsPerSample.Sixteen, AudioChannel.Mono);
            synth.SetOutputToWaveFile(wavPath, format);
            synth.SpeakProgress += (sender, args) => words.Add(new SpokenWord {
                Text = args.Text,
                StartTicks = args.AudioPosition.Ticks,
                CharPosition = args.CharacterPosition,
                CharCount = args.CharacterCount
            });
            synth.Speak(text);
            synth.SetOutputToNull();
        }
        return words;
    }
}
"@

$culture = [System.Globalization.CultureInfo]::GetCultureInfo('pt-BR')
$probe = New-Object System.Speech.Synthesis.SpeechSynthesizer
$voice = $probe.GetInstalledVoices($culture) | Where-Object { $_.Enabled } | Select-Object -First 1
$probe.Dispose()
if ($null -eq $voice) {
    Write-Error 'no pt-BR voice installed for System.Speech'
    exit 3
}
$voiceName = $voice.VoiceInfo.Name

New-Item -ItemType Directory -Force $OutDir | Out-Null
$utf8 = New-Object System.Text.UTF8Encoding $false
$utterances = [System.IO.File]::ReadAllText($InputJson, $utf8) | ConvertFrom-Json
$result = @()
foreach ($utterance in $utterances) {
    $wav = Join-Path $OutDir ($utterance.id + '.wav')
    $words = [FixtureTts]::Speak($voiceName, $utterance.text, $wav)
    $result += [pscustomobject]@{
        id    = $utterance.id
        words = @($words | ForEach-Object {
                [pscustomobject]@{ text = $_.Text; start_ticks = $_.StartTicks; char_position = $_.CharPosition; char_count = $_.CharCount }
            })
    }
}
$json = [pscustomobject]@{ voice = $voiceName; utterances = $result } | ConvertTo-Json -Depth 6
[System.IO.File]::WriteAllText((Join-Path $OutDir 'words.json'), $json, $utf8)