; LowMonitor tek setup exe (ADR-0038). Derleme (repo kökünden, release build'den sonra):
;   ISCC /DMyVersion=1.1.0 installer\lowmonitor.iss   → target\setup\LowMonitor-Setup-1.1.0.exe
; scripts\install.ps1 ile aynı adımlar; %ProgramData%\LowMonitor verisi (key, log, config) hiçbir zaman silinmez.
#ifndef MyVersion
  #define MyVersion "0.0.0"
#endif

[Setup]
AppId={{6C0E5B9A-4F1D-4E43-9B3E-1A7D2C0B9F51}
AppName=LowMonitor
AppVersion={#MyVersion}
AppPublisher=kalkanozgur
DefaultDirName={autopf}\LowMonitor
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\target\setup
OutputBaseFilename=LowMonitor-Setup-{#MyVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Süreçleri PrepareToInstall kendisi kapatır.
CloseApplications=no
UninstallDisplayIcon={app}\LowMonitor.exe
SetupIconFile=..\assets\lowmonitor.ico

[Languages]
Name: "turkish"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
turkish.CTray=Bildirim simgesi ve taskbar göstergeleri (zorunlu)
english.CTray=Notification icon and taskbar indicators (required)
turkish.CSvc=Kayıt servisi: geçmiş ve alarmlar için arka planda ölçer
english.CSvc=Recording service: measures in the background for history and alarms
turkish.CUi=Pencere: canlı grafikler, geçmiş, süreçler, ayarlar
english.CUi=Window: live charts, history, processes, settings
turkish.CFw=Telefon bağlantısı için güvenlik duvarı izni (yalnız ev / özel ağ)
english.CFw=Firewall permission for the phone connection (home / private network only)
turkish.CHook=Claude Code etkinlik balonu (Ayarlar ▸ AI'dan açılır)
english.CHook=Claude Code activity bubble (turned on in Settings ▸ AI)
turkish.CNet=Geliştiriciler için ağ arayüzü (WebSocket); telefon seçeneği de açıksa ağdan erişilir
english.CNet=Network interface for developers (WebSocket); reachable from the network only with the phone option
turkish.CDump=Kayıtları dosyaya aktarma aracı (komut satırı)
english.CDump=Tool to export records to a file (command line)
turkish.CRunTray=LowMonitor'ü başlat
english.CRunTray=Start LowMonitor
turkish.PTitle=Nasıl kullanacaksın?
english.PTitle=How will you use it?
turkish.PSub=Birini seç; sonraki sayfada ayrıntısını değiştirebilirsin.
english.PSub=Pick one; you can adjust the details on the next page.
turkish.PBasic=Temel: canlı grafikler, geçmiş, süreçler, alarmlar ve taskbar göstergesi
english.PBasic=Basic: live charts, history, processes, alarms and the taskbar indicator
turkish.PClaude=Claude kullanıcısı: Temel + Claude Code / Codex kullanım limiti ve etkinlik balonu
english.PClaude=Claude user: Basic + Claude Code / Codex usage limits and activity bubble
turkish.PPhone=Telefonlu: Temel + LowDeck uygulamasıyla telefondan izleme
english.PPhone=With phone: Basic + monitoring from your phone with the LowDeck app
turkish.PFull=Tam: hepsi ve geliştirici araçları
english.PFull=Full: everything, plus the developer tools
turkish.QTitle=Neler açık olsun?
english.QTitle=What should be on?
turkish.QSubFresh=İşaretlemediklerin kapalı kalır.
english.QSubFresh=Anything you leave unticked stays off.
turkish.QSubUpdate=LowMonitor güncellenecek. Değiştirmezsen mevcut ayarların aynen kalır.
english.QSubUpdate=LowMonitor will be updated. Your settings stay as they are unless you change something here.
turkish.QPhone=Telefondan izleyeceğim (bu bilgisayar ev ağında dinler)
english.QPhone=Watch from my phone (this computer listens on the home network)
turkish.QClaude=Claude Code / Codex kullanıyorum (kullanım limiti ve etkinlik)
english.QClaude=I use Claude Code / Codex (usage limits and activity)
turkish.QBalloon=Alarm olunca Windows bildirimi göster
english.QBalloon=Show a Windows notification when there is an alarm
turkish.QUpdate=Yeni sürüm çıkınca haber ver (günde bir GitHub'a bağlanır)
english.QUpdate=Tell me about new versions (connects to GitHub once a day)
turkish.QAdvanced=Gelişmiş: bileşenleri tek tek seçeceğim
english.QAdvanced=Advanced: let me choose the components one by one
turkish.MOn=açık
english.MOn=on
turkish.MOff=kapalı
english.MOff=off
turkish.MPhone=Telefondan izleme
english.MPhone=Watching from the phone
turkish.MBalloon=Windows bildirimi
english.MBalloon=Windows notifications
turkish.MUpdate=Yeni sürüm haberi
english.MUpdate=New version notice

[Types]
Name: "full"; Description: "Full"
Name: "custom"; Description: "Custom"; Flags: iscustom

[Components]
; Seçimi sorular yapar (ApplyAnswers); bu sayfa yalnız "Gelişmiş" işaretliyse görünür (ADR-0058).
Name: "tray"; Description: "{cm:CTray}"; Types: full custom; Flags: fixed
Name: "svc"; Description: "{cm:CSvc}"; Types: full
Name: "ui"; Description: "{cm:CUi}"; Types: full
Name: "phonefw"; Description: "{cm:CFw}"; Types: full
Name: "hook"; Description: "{cm:CHook}"; Types: full
Name: "net"; Description: "{cm:CNet}"; Types: full
Name: "dump"; Description: "{cm:CDump}"; Types: full

[Registry]
; Yanıtlar: temiz kurulumda hep, güncellemede yalnız değişince yazılır. Değer yoksa tray bölümü kurulu sayar.
; Lan: ağ izni (svc --no-lan ve güvenlik duvarı kuralları, ADR-0041)
Root: HKLM; Subkey: "Software\LowMonitor"; ValueType: dword; ValueName: "Lan"; ValueData: "{code:PhoneVal}"; Flags: uninsdeletevalue; Check: PhoneSet
Root: HKLM; Subkey: "Software\LowMonitor"; ValueType: dword; ValueName: "Phone"; ValueData: "{code:PhoneVal}"; Flags: uninsdeletevalue; Check: PhoneSet
Root: HKLM; Subkey: "Software\LowMonitor"; ValueType: dword; ValueName: "Claude"; ValueData: "{code:ClaudeVal}"; Flags: uninsdeletevalue; Check: ClaudeSet

[Files]
Source: "..\target\release\lowmon-tray.exe"; DestDir: "{app}"; Components: tray; Flags: ignoreversion
Source: "..\target\release\lowmon-svc.exe"; DestDir: "{app}"; Components: svc; Flags: ignoreversion
Source: "..\target\release-ui\lowmon-ui.exe"; DestDir: "{app}"; Components: ui; Flags: ignoreversion
Source: "..\target\release\lowmon-net.exe"; DestDir: "{app}"; Components: net; Flags: ignoreversion
Source: "..\target\release\lowmon-hook.exe"; DestDir: "{app}"; Components: hook; Flags: ignoreversion
Source: "..\target\release\lwm-dump.exe"; DestDir: "{app}"; Components: dump; Flags: ignoreversion
Source: "..\target\release\LowMonitor.exe"; DestDir: "{app}"; Components: tray; Flags: ignoreversion

[Icons]
; Başlat menüsü kökü (ADR-0049): kurulu bileşenleri açan başlatıcı. Windows 11 kategori görünümü
; uygulamayı kendisi sınıflar; kurucu kategori seçemez.
Name: "{autoprograms}\LowMonitor"; Filename: "{app}\LowMonitor.exe"; WorkingDir: "{app}"

[Run]
; Servis: kurar (DACL, LocalService, "LowMonitor net" firewall kuralı) + başlatır.
Filename: "{app}\lowmon-svc.exe"; Parameters: "install"; Components: svc; Flags: runhidden waituntilterminated; Check: NetOn
Filename: "{app}\lowmon-svc.exe"; Parameters: "install --no-lan"; Components: svc; Flags: runhidden waituntilterminated; Check: not NetOn
Filename: "{app}\lowmon-svc.exe"; Parameters: "start"; Components: svc; Flags: runhidden waituntilterminated
; Telefon (lowmon-deck tray içinde): tray menüsündeki "Firewall kuralı ekle" ile aynı. shortcut: port sabit 47810 (deck.toml'da değiştiyse menüden).
Filename: "netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LowMonitor deck"""; Flags: runhidden waituntilterminated; Check: FwReset
Filename: "netsh.exe"; Parameters: "advfirewall firewall add rule name=""LowMonitor deck"" dir=in action=allow protocol=TCP localport=47810 profile=private remoteip=localsubnet program=""{app}\lowmon-tray.exe"""; Components: phonefw; Flags: runhidden waituntilterminated; Check: LanOn
Filename: "netsh.exe"; Parameters: "advfirewall firewall add rule name=""LowMonitor deck"" dir=in action=allow protocol=UDP localport=47811 profile=private remoteip=localsubnet program=""{app}\lowmon-tray.exe"""; Components: phonefw; Flags: runhidden waituntilterminated; Check: LanOn
; HKCU kayıtları kurulumu başlatan (yükseltilmemiş) kullanıcıya yazılır.
Filename: "{app}\lowmon-tray.exe"; Parameters: "{code:SetupArgs}"; Flags: runasoriginaluser runhidden waituntilterminated; Check: PhoneSet
Filename: "{app}\lowmon-tray.exe"; Parameters: "--autostart on"; Flags: runasoriginaluser runhidden waituntilterminated
Filename: "{app}\lowmon-tray.exe"; Description: "{cm:CRunTray}"; Flags: runasoriginaluser nowait postinstall

[UninstallRun]
Filename: "taskkill.exe"; Parameters: "/F /IM lowmon-tray.exe /IM lowmon-ui.exe /IM lowmon-net.exe"; Flags: runhidden waituntilterminated; RunOnceId: "kill"
Filename: "{app}\lowmon-tray.exe"; Parameters: "--autostart off"; Flags: runhidden waituntilterminated; RunOnceId: "autostart"
; Claude Code / Antigravity hook girdileri silinen exe'yi çağırmasın. shortcut: başka yönetici hesabıyla kaldırılırsa o hesabın dosyalarına bakar (autostart gibi).
Filename: "{app}\lowmon-tray.exe"; Parameters: "--hooks off"; Flags: runhidden waituntilterminated; RunOnceId: "hooks"
Filename: "{app}\lowmon-svc.exe"; Parameters: "uninstall"; Flags: runhidden waituntilterminated skipifdoesntexist; RunOnceId: "svc"
Filename: "netsh.exe"; Parameters: "advfirewall firewall delete rule name=""LowMonitor deck"""; Flags: runhidden waituntilterminated; RunOnceId: "fw"

[Code]
const
  Q_PHONE = 0;
  Q_CLAUDE = 1;
  Q_BALLOON = 2; // 2 ve 3 yalnız temiz kurulumda; güncellemede uygulamanın Ayarlar'ı yönetir
  Q_UPDATE = 3;

var
  Fresh: Boolean;
  Profile, Ask: TInputOptionWizardPage;
  Applied: Integer;              // yanıtlara işlenmiş profil (-1 = yok)
  WasPhone, WasClaude: Boolean;  // güncellemeden önceki durum

// Temiz kurulum = hedef klasörde tray yok. InitializeSetup'ta bir kez hesaplanır (dosyalar kopyalanmadan önce).
function InitializeSetup(): Boolean;
begin
  Fresh := not FileExists(ExpandConstant('{autopf}\LowMonitor\lowmon-tray.exe'));
  Result := True;
end;

// Önceki kurulumda bölüm var mı: kayıt varsa o, yoksa (1.4.4 ve öncesi) bileşen seçimi.
function Had(const Feature, Component: String): Boolean;
var V: Cardinal;
begin
  if RegQueryDWordValue(HKLM, 'Software\LowMonitor', Feature, V) then
    Result := V <> 0
  else
    Result := WizardIsComponentSelected(Component);
end;

procedure InitializeWizard;
var Sub: String;
begin
  Applied := -1;
  // Hazır tür kutusu yok: seçim yanıtlardan gelir
  WizardForm.TypesCombo.Visible := False;
  WizardForm.ComponentsList.Height := WizardForm.ComponentsList.Height + WizardForm.ComponentsList.Top - WizardForm.TypesCombo.Top;
  WizardForm.ComponentsList.Top := WizardForm.TypesCombo.Top;
  Profile := CreateInputOptionPage(wpWelcome, CustomMessage('PTitle'), CustomMessage('PSub'), '', True, False);
  Profile.Add(CustomMessage('PBasic'));
  Profile.Add(CustomMessage('PClaude'));
  Profile.Add(CustomMessage('PPhone'));
  Profile.Add(CustomMessage('PFull'));
  Profile.SelectedValueIndex := 0;
  if Fresh then Sub := CustomMessage('QSubFresh') else Sub := CustomMessage('QSubUpdate');
  Ask := CreateInputOptionPage(Profile.ID, CustomMessage('QTitle'), Sub, '', False, False);
  Ask.Add(CustomMessage('QPhone'));
  Ask.Add(CustomMessage('QClaude'));
  if Fresh then
  begin
    Ask.Add(CustomMessage('QBalloon'));
    Ask.Add(CustomMessage('QUpdate'));
  end else begin
    WasPhone := Had('Phone', 'phonefw');
    WasClaude := Had('Claude', 'hook');
    Ask.Values[Q_PHONE] := WasPhone;
    Ask.Values[Q_CLAUDE] := WasClaude;
  end;
  Ask.Add(CustomMessage('QAdvanced'));
end;

function Phone: Boolean;
begin
  Result := Ask.Values[Q_PHONE];
end;

function Claude: Boolean;
begin
  Result := Ask.Values[Q_CLAUDE];
end;

function Advanced: Boolean;
begin
  Result := Ask.Values[Ask.CheckListBox.Items.Count - 1];
end;

function PhoneSet: Boolean;
begin
  Result := Fresh or (Phone <> WasPhone);
end;

function ClaudeSet: Boolean;
begin
  Result := Fresh or (Claude <> WasClaude);
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := ((PageID = Profile.ID) and not Fresh) or ((PageID = wpSelectComponents) and not Advanced);
end;

procedure Select(const Component: String; On: Boolean);
begin
  if On then WizardSelectComponents(Component) else WizardSelectComponents('!' + Component);
end;

// Yanıtlar → bileşenler. Güncellemede yalnız değişen yanıt uygulanır; gerisi önceki seçimde kalır.
procedure ApplyAnswers;
begin
  if Fresh then
  begin
    Select('net', Profile.SelectedValueIndex = 3);
    Select('dump', Profile.SelectedValueIndex = 3);
  end;
  if PhoneSet then Select('phonefw', Phone);
  if ClaudeSet then Select('hook', Claude);
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if CurPageID = Profile.ID then
  begin
    // Profil değişmediyse kullanıcının işaretledikleri korunur
    if Profile.SelectedValueIndex <> Applied then
    begin
      Applied := Profile.SelectedValueIndex;
      Ask.Values[Q_CLAUDE] := (Applied = 1) or (Applied = 3);
      Ask.Values[Q_PHONE] := (Applied = 2) or (Applied = 3);
    end;
  end
  else if CurPageID = Ask.ID then
    ApplyAnswers;
end;

function Line(const Name: String; On: Boolean): String;
begin
  if On then Result := CustomMessage('MOn') else Result := CustomMessage('MOff');
  Result := Name + ': ' + Result;
end;

function UpdateReadyMemo(Space, NewLine, MemoUserInfoInfo, MemoDirInfo, MemoTypeInfo, MemoComponentsInfo, MemoGroupInfo, MemoTasksInfo: String): String;
begin
  Result := Line(CustomMessage('MPhone'), Phone) + NewLine + Line('Claude Code / Codex', Claude);
  if Fresh then
    Result := Result + NewLine + Line(CustomMessage('MBalloon'), Ask.Values[Q_BALLOON]) + NewLine + Line(CustomMessage('MUpdate'), Ask.Values[Q_UPDATE]);
  if Advanced then
    Result := Result + NewLine + NewLine + MemoComponentsInfo;
end;

function PhoneVal(Param: String): String;
begin
  if Phone then Result := '1' else Result := '0';
end;

function ClaudeVal(Param: String): String;
begin
  if Claude then Result := '1' else Result := '0';
end;

// Ağ izni: yanıt verildiyse o; güncellemede değişmediyse önceki seçim (kayıt yoksa eski davranış = açık).
function LanOn: Boolean;
var V: Cardinal;
begin
  if PhoneSet then
    Result := Phone
  else
    Result := not (RegQueryDWordValue(HKLM, 'Software\LowMonitor', 'Lan', V) and (V = 0));
end;

function NetOn: Boolean;
begin
  Result := LanOn and WizardIsComponentSelected('net');
end;

// Telefon kuralı yalnız yeniden eklenecekse ya da yanıt değiştiyse silinir: tray menüsünden eklenen kural kalır.
function FwReset: Boolean;
begin
  Result := PhoneSet or (LanOn and WizardIsComponentSelected('phonefw'));
end;

function OnOff(B: Boolean): String;
begin
  if B then Result := 'on' else Result := 'off';
end;

function SetupArgs(Param: String): String;
begin
  Result := '--setup lan=' + OnOff(Phone);
  if Fresh then
    Result := Result + ' balloons=' + OnOff(Ask.Values[Q_BALLOON]) + ' update=' + OnOff(Ask.Values[Q_UPDATE]);
end;

procedure Run(const Exe, Params: String);
var Code: Integer;
begin
  Exec(Exe, Params, '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

// Kopyalamadan önce: kilitleyen süreçler + eski servis (seal yazılır, veri kalır) + eski LowDeck / ai-usage-bar izleri.
// shortcut: install.ps1'deki ai-usage-bar CSV/session.bin taşıma yok (v1.0 kurulumları zaten taşıdı).
function PrepareToInstall(var NeedsRestart: Boolean): String;
var Code, I: Integer;
begin
  Result := '';
  Run('taskkill.exe', '/F /IM LowMonitor.exe /IM lowmon-tray.exe /IM lowmon-ui.exe /IM lowmon-net.exe /IM lowmon-hook.exe /IM lowdeck-agent.exe /IM lowdeck-desktop.exe /IM claude-usage-bar.exe');
  if FileExists(ExpandConstant('{app}\lowmon-svc.exe')) then
  begin
    Run(ExpandConstant('{app}\lowmon-svc.exe'), 'uninstall');
    // SCM silmeyi süreç kapanınca tamamlar; exe kilidi kalkana kadar bekle (≤ 10 s)
    for I := 1 to 50 do
    begin
      Exec('cmd.exe', '/c tasklist /FI "IMAGENAME eq lowmon-svc.exe" | find /I "lowmon-svc.exe" >nul', '', SW_HIDE, ewWaitUntilTerminated, Code);
      if Code <> 0 then Break;
      Sleep(200);
    end;
  end;
  ExecAsOriginalUser('reg.exe', 'delete HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v LowDeckAgent /f', '', SW_HIDE, ewWaitUntilTerminated, Code);
  ExecAsOriginalUser('reg.exe', 'delete HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v ClaudeUsageBar /f', '', SW_HIDE, ewWaitUntilTerminated, Code);
  ExecAsOriginalUser('reg.exe', 'delete HKCU\Software\LowMonitor /v UiExe /f', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Run('netsh.exe', 'advfirewall firewall delete rule name="LowDeck agent"');
end;
