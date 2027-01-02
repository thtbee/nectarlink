# Example: a status in Nectar Island

Two small scripts that show any number or short text in Nectar Island through
NectarLink's [local API](../../../api.md#post-v1island): a quota, a build, a
download. Call them from your own script or program, or take from them what you need.

They don't know where your number comes from. [CC Switch](https://github.com/farion1231/cc-switch),
for one, shows AI quotas in its own window and tray only and gives them to no other
program (checked on 1 January 2027), so a script has to get its number elsewhere.

## Try it

1. In NectarLink, turn on **Nectar Island** in **Settings › General** and **Local automation API** in
   **Settings › Connection**. On a Mac, pick **Floating** under **Island style**.
2. Send a status. On Windows:

   ```powershell
   .\island-status.ps1 -Program "My quota" -Icon sparkle -Text "62% left" -Value 62 `
     -ResetsAt (Get-Date).AddHours(2) -Line "Session=62%", "Week=80%"
   ```

   On Linux and macOS:

   ```bash
   ./island-status.sh '{ "program": "My quota", "icon": "sparkle", "text": "62% left", "value": 62 }'
   ```

3. NectarLink asks you once whether **My quota** may show a status. Click **Allow**. The question stays for two minutes;
   if you miss it, it comes back when the script sends again an hour later.
4. Take it away:

   ```powershell
   .\island-status.ps1 -Program "My quota" -Remove
   ```

   ```bash
   ./island-status.sh '{ "program": "My quota", "remove": true }'
   ```

A status goes by itself after ten minutes, or after the `seconds` you send, so a script that stops
leaves nothing behind. To keep it, send it again before then, from Task Scheduler, cron or a loop:

```powershell
while ($true) {
    $drive = Get-PSDrive C
    $used = 100 * $drive.Used / ($drive.Used + $drive.Free)
    try {
        .\island-status.ps1 -Program "Disk C" -Icon folder -Text ("{0:N0} GB free" -f ($drive.Free / 1GB)) -Value $used -Seconds 120
    } catch {
        Write-Warning $_  # not allowed yet, or NectarLink is starting again: the next round tries once more
    }
    Start-Sleep 60
}
```
