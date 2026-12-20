# Sets TODOIST_API_TOKEN (user scope) without echoing it. Run in your own terminal.
$sec = Read-Host -AsSecureString 'Todoist API token (Settings > Integrations > Developer)'
$plain = [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec))
if (-not $plain) { Write-Error 'empty token'; exit 1 }
[Environment]::SetEnvironmentVariable('TODOIST_API_TOKEN', $plain, 'User')
Write-Host 'TODOIST_API_TOKEN set (User).'
