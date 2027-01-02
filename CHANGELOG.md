# Changelog
Format: Keep a Changelog. Sürümleme: SemVer (CLAUDE.md > Build / test / CI).

## [Unreleased]
### Eklendi
- Fare AI bloğunda kısa süre durunca balon bütün açık oturumlara (ve en yeni üç bitene) alt ajanlarıyla büyür; satıra tık o oturumu açar, bitti / hata kaydını kapatır (ADR-0104)

### Değişti
- Ayarlar sayfası yenilendi: 7 yerine 5 kategori, grup başına tek kart, dar pencerede kategoriler üstte. Değişiklikler Kaydet'e basmadan uygulanır; geçersiz sayı eski hâline döner ve nedeni yazar (ADR-0106)
- Tekerlekle ses anahtarı kalıcı: yeniden başlatınca korunur (ADR-0106)
- Hücre ızgarası klavyeyle de kullanılır; ızgara içinde taşınan kapalı hücre kapalı kalır (ADR-0106)
- AI balonu tek liste: iki ayrı balonun yerine en önemli 3 oturum hep görünür, en acili en altta. Plan adımı, son araç ve araç süresi her zaman yazar; çalışan satırlar tıkı alttaki pencereye geçirir (ADR-0104)
- Oturum listesi dururken yarı saydam, arkası görünür; fareyle büyüyünce opak (ADR-0105)

### Kaldırıldı
- "Ayrıntılı balon" ve "Balon şeffaflığı" ayarları, kayan yazı ve balonun solması (ADR-0104). `taskbar.toml`'daki eski anahtarlar yok sayılır
- Ayarlar'daki "Hücre:" satırları (ızgara yeter), "Alarmları 1 saat sustur" (tepsi menüsünde), "Rapor oturumu" ve ortak "Monitör" (dosyadan değişir, kayıtlı değer geçerli) (ADR-0106)

### Düzeltildi
- AI balonunda satıra tık, veri klasörü `%APPDATA%` dışında olan ek Claude masaüstünün oturumunu o pencerede açar (varsayılan Claude'a gidiyordu); satırda klasör adı yerine oturum başlığı yazar
- Varsayılan Claude hesabı başka bir girişten (`.claude-*`) okunurken arayüzdeki Claude geçmişi ve "dolar ~" tahmini güncellenmeye devam eder
- Claude masaüstünde Code oturumu açıkken varsayılan Claude girişinin süresi dolan token'ı yenilenir (uygulamanın kendi `claude.exe`'si artık CLI sayılmıyor)
- AI balonundan ya da bloğundan Claude oturumu açılınca tray'de her tıkta 13 tutamaç kalmıyor
- `.claude` gibi ajan klasörleri junction ile başka sürücüye taşınmışsa kurulumdan sonra açılan tray de onlara erişir (hook kurulumu `os error 448` veriyordu); klasörü taşınmamış kullanıcıda değişiklik yok

## [1.8.0] - 2026-12-28
### Eklendi
- Canlı ve Geçmiş'te grafik verisi gelene kadar iskelet görünür; veri kesilince ya da yeni aralık yüklenirken son grafik silinmez, soluk kalır (ADR-0103)
- Arka plan uygulaması kapalıysa arayüzdeki uyarıda "Başlat" (ADR-0103)
- AI balonu, turu bitmiş ama arka planda işi süren Claude oturumunu "Bitti · N arka planda" ve ilk işin açıklamasıyla gösterir (ADR-0101)
- Ayrıntılı balonda süren alt ajanlar, 30 sn'yi aşan aracın süresi ve izin bekleyen aracın adı (ADR-0101)
- Taskbar göstergesinin en solunda çekirdek başına yük çubukları; hibrit dizüstünde GPU sütunu çalışan kartı gösterir (tümleşik `GPU`, ayrık `dG`; sıcaklık ayrığın, uyuyorsa `uyku`) (Ayarlar ▸ Taskbar göstergeleri, ADR-0097–0099). Bu ayarlar değiştirildikten sonra eski sürüme dönülürse taskbar ayarları varsayılana döner
- Süreçler'de süreç başına anlık ağ hızı (servis gerekir, yalnız sekme açıkken dinler) ve başlangıçtan beri yazılan / okunan toplam G/Ç (ADR-0095)
- Süreçler'de uygulama başına son 24 saatin ağ kullanımı (Windows kaydından, yönetici gerekmez) (ADR-0094)
- Görev çubuğunda disk kullanımı hücresi (`DISK: 12 %`, en meşgul diskin aktif süresi) disk sıcaklığının yerini alır; sıcaklık Ayarlar ▸ Hücre yerleşimi'ndeki yedek yuvadan ızgaraya sürüklenebilir (ADR-0085). Hücre aç / kapa değiştirildikten sonra eski sürüme dönülürse taskbar ayarları varsayılana döner
- AI simgelerinin üstünde oturum sayaçları: süren, soru bekleyen, biten (ADR-0082)
- Sistem göstergesi hücreleri Ayarlar'da sürükle-bırakla yeniden sıralanır (ADR-0083). Sıra değiştirildikten sonra eski sürüme dönülürse taskbar ayarları varsayılana döner
- Tepsi simgesi ilk açılışta saatin yanında görünür; sağ tık menüsü sistem temasını izler (ADR-0090)
- Yeni tepsi simgesi: CPU ve ortadan yarık RAM için dört bölme, sarı / turuncu / kırmızı yük kademeleri, AI çalışırken mor çizgi; ekran ölçeğine göre gerçek boyutunda çizilir (ADR-0086)
- Uygulama, kısayol ve exe simgeleri tepsi simgesinin yeni temasında; servis, net ve hook exe'lerinde de simge var
- Tepsi simgesine sol tık ayarlanabilir: arayüz, Süreçler (varsayılan), AI panosu, menü, hiçbiri (ADR-0087, ADR-0100)
- Ayarlar'da Codex ve OpenCode etkinlik hook'ları (kur / kaldır)
- Süreç ayrıntısında "Dosya konumunu aç"
- Süreçler üst şeridinde diske taşan bellek ve dizüstünde pil yüzdesi + güç; pil doluyken işlemcinin gücü (W) (ADR-0100)
- Süreçler'de süreç başına G/Ç ve GPU sütunları, üstte CPU / bellek / disk / ağ / GPU toplamları (ADR-0089)
- Geçmiş'te ve Canlı'da hibrit sistemlerin ayrık ve tümleşik GPU kullanımı ayrı çizgiler (ADR-0089, 0099)
- Geçmiş kartları başlığından sürüklenerek sıralanır (ADR-0093)
- Canlı sekmesinde tüm sağlayıcıların AI kota kartları (ADR-0093)

### Değişti
- Bağlantı ve alarm uyarıları başlık satırında, zilin solunda: sayfa artık kaymaz (ADR-0103)
- Arayüz kopukken 2 s'de bir denetler; arka plan uygulaması açılınca 30 s'ye kadar beklemez (ADR-0103)
- Codex göstergesi en yeni kaydı satır zamanından seçer; süresi dolan pencere "—" yerine "↻"; kota değişmeden 6 dakikada solmaz (ADR-0101)
- Açık aracı olan AI oturumu 10 dk yerine 60 dk sessizlikte düşer; araç hatası balonuna tık oturumu silmez (ADR-0101)
- Taskbar'daki sistem göstergesine tık her zaman Canlı sekmesini açar (ADR-0100)
- Taskbar göstergesi beş tonlu: boşta gri, sonra beyaz, sarı, turuncu, kırmızı (ADR-0097)
- Taskbar ve simgedeki CPU % artık son ~5 sn'nin ortalaması: tek saniyelik sıçramalar "%100" yazdırmıyor (ADR-0096)
- AI sekmesi hızlı açılır: token satırları diskte önbelleklenir (okuma ~3,5–7 sn → ~0,15 sn), kotalar raporu beklemez, yüklenirken iskelet görünür (ADR-0093)
- Süreç listesi tamponu gereken boyuta göre ayrılır (sabit 512 KB ilk blok yok): servis, arayüz ve tray'de ~0,66 MB daha az bellek (mikro ölçüm)
- Tümleşik (ikinci) GPU 2 s yerine 10 s'de bir örneklenir (geçmişte 10 s ortalaması): sensör okuması CPU'su ~6,1 → ~3,5 ms (mikro ölçüm)
- Süreçler sekmesi ayrık GPU'ya ikinci kez sormuyor (toplam tray'den): GPU örneği CPU'su ~7 → ~5 ms, süresi 70 → 5 ms (ayrı ölçüm; uygulama CPU'sunda fark gürültü içinde)
- Sağ tık menüsü sadeleşti, alt menüler kalktı; ayarlar Ayarlar sayfasında (ADR-0088)
- AI sekmesi tek pano oldu: Claude, Codex, Antigravity ve OpenCode token harcaması, proje / model sıralaması, ısı haritası, kota kartları (ADR-0084)
- Menü sırası Canlı, Geçmiş, Süreçler, AI; Olaylar sağ üstteki zilde
- AI panosu: kota çubuğunda zaman işareti ve dolma tahmini, grafik sütunu / model / proje ile süzme, oturum ayrıntısı, "ne değişti" satırları
- Penceresiz `codex exec` kayıtları (limit dolunca) artık Codex kotasını gizlemiyor
- OpenCode çalışırken barın ucunda geçici simge (bitince 60 sn yeşil kalır); etkinlik eklentisi kendiliğinden kurulur (ADR-0081)
- Kurulum / güncellemeden sonraki ilk açılışta seçili sağlayıcıların hook'ları kendiliğinden kurulur; menüde sağlayıcı başına tek kutu (ADR-0080)
- Uzun satır görünümü (`S %8 · 2s14dk`) menü ve Ayarlar'dan seçilebilir
- Codex (ChatGPT uygulaması) etkinliği: menüden hook kurulumu, ChatGPT simgesi, çalışırken Claude ile aynı sarı yanıp sönme (ADR-0079)
- Taskbar AI satırları kısaldı: `S %8 · 4s16dk` yerine `%8 · 4s` (ADR-0079)
- Claude Code'un alt ajan / konsey olarak çalıştırdığı `agy` bitince yeşil "Bitti" balonu kalmaz; hata balonu kalır (ADR-0078)
- Üstteki balon alttaki "çalışıyor" balonu küçülünce ya da kapanınca geri iner; imleç üstündeyken yerinde kalır (ADR-0078)
- Antigravity kapalıyken kota boş görünmez: son okunan değer kalır, eskiyince soluklaşır ve "N dk önce" yazar; sıfırlanan pencere düşer. `agy` alt ajanı bitince (Antigravity hook'u kuruluysa) kota bir kez daha okunur (ADR-0077)

### Düzeltildi
- Canlı'da kayıttan doldurulan sıcaklık ve GPU çizgisi testere dişi görünmüyor; ilk açılışta boş kalan son dakikanın sıcaklığı sonradan tamamlanıyor
- Süreçler, imleç listenin üstündeyken açılınca CPU, GPU ve ağ sütunları boş kalmıyor: liste ilk değerler geldikten sonra sabitlenir
- PC'nin ağ adresi değişince arayüzün bağlantısı kopmuyor, 5 dakikalık grafik silinmiyor (ADR-0103)
- Yönetici olarak açılan servis ayarı penceresi normal pencerenin bağlantısını koparmıyor (ADR-0103)
- Geçmiş sorgusu sırasında kopma "Yükleniyor…" yazısını asılı bırakmıyor; bağlantı gelince sorgu yinelenir
- Bir pencere kapanırken açılan diğerinin canlı verisi durabiliyordu (abonelik yarışı)
- Saat aylarca ileri kaçıp bir gün öyle kalınca geçmiş silinmiyor; yeni tarihe 7 günlük kayıttan sonra güvenilir (ADR-0102)
- Bozulan kayıt dosyası kırpılmıyor, `.lwm.bad-N` olarak saklanıyor (ADR-0102)
- Servis ayarı kaydı: disk doluyken eski ayar korunur, boş `config.toml` üzerine kaydedilmez (saklama süresi ve alarm kuralları kaybolmuyor)
- Alarm süresi, ölçüm gelmeyen zamanı saymıyor
- Telefon sunucusu aşırı büyük geçmiş aralığında çökmüyor; art arda 5 hatalı anahtar gönderen adres bir dakika kabul edilmez (ADR-0102)
- Servis kurulumu, yöneticiye ait olmayan veri klasörünü kabul etmiyor (ADR-0102)
- Servis normal durunca Windows bunu hata saymıyor: olay günlüğüne "beklenmedik kapanma" yazılmaz, 5 sn sonra yeniden başlatma planlanmaz
- AI balonu tam ekran video ve oyunun üstünde kalmaz (bekliyor / bitti / hata balonu da), kenarlıksız ve F11 tam ekran dahil
- Gizlenmiş balon AI bloğuna tıkla kapanmaz; Codex / OpenCode araç olayları Antigravity sayılmaz; AI göstergesi kapalıyken OpenCode yanıp sönme zamanlayıcısı kalkar
- Tepsi simgesine ya da göstergeye tık, tam ekran açık arayüz penceresini küçültmüyor
- Tray, uyuyan ayrık GPU'yu 2 saniyede bir uyandırmıyor; uyurken kullanım %0, sıcaklık boş (ADR-0091)
- Arayüz penceresi (başlık çubuğu, görev çubuğu, Alt+Tab) genel exe simgesi yerine LowMonitor simgesini gösteriyor
- `agy usage` zaman aşımında `agy`'nin başlattığı `language_server` geride kalmıyor
- `agy` çıktıktan sonra başlattığı süreç çıktıyı açık tutarsa AI kotası okuması takılmıyor
- Süreç ayrıntısında uzun yol "E:" sonrasında kırılmıyor; panel sığdığı için "Sonlandır" düğmesi kesilmiyor
- Ayarlar'daki "Alt ajan ayrıntısı" kutusu hiçbir şeyi değiştirmiyordu; ADR-0068 Faz 2'ye kadar gizlendi (`[ai] bubble_agents` korunur)
- Codex hook'ları PowerShell kabuğunda hiç çalışmıyordu (tırnaklı komut); hook'lar yeniden yazılır, Codex'te yeniden güven onayı gerekir
- ChatGPT simgesi Codex etkinliğinde beyaz kalıyordu; artık çalışırken sarı yanıp söner, beklerken turuncu, bitince yeşil
- Codex (ChatGPT uygulaması) ücretsiz planında iki günlük kota penceresinden biri gösterilmiyordu; artık ilki `S`, ikincisi `W`
- Büyük monitörde açık kalan arayüz penceresi küçük ekranda ekrandan büyük açılmıyor; sığmıyorsa varsayılan boyutta ortalanır
- Hücre yerleşimi: hücreye tıklamak açar / kapatır, ızgaraya sürüklenen kapalı hücre açılır (kapalı hücreler gri kalıyordu; ADR-0092)

## [1.7.0] - 2026-12-23
### Eklendi
- Ayrıntılı AI balonu (ADR-0067, `taskbar.toml` `[ai] bubble_verbose`, Ayarlar ▸ Taskbar göstergeleri ▸ "Ayrıntılı balon"; varsayılan kapalı): 4 satır proje / durum / `Adım n/m · metin` / son araç. Plan adımı Claude Code'un `update_plan` / `TodoWrite` çağrısından; adım değişince daktilo, uzun adım kayan yazı (çalışırken ≤ 4 balon çizimi/sn); bu görünümde "çalışıyor" balonu solmaz
- Antigravity veri toplama (ADR-0067 Faz 2 için): tanınmayan araçların adı ve argüman adları tray log'una bir kez yazılır (değerler yazılmaz)
- AI balonu şeffaflık ayarı (ADR-0069, `[ai] bubble_transparency`, Ayarlar ▸ Taskbar göstergeleri ▸ "Balon şeffaflığı"; varsayılan %45). "Çalışıyor" balonunun üzerine gelince balon saydamlaşır, altındaki yazı okunur; bekliyor / hata / bitti balonu saydamlaşmaz
- AI balonunda hesap harfi (ADR-0071): birden çok Claude hesabı gösterilirken sağ üst köşede, göstergedeki rozetle aynı
- Tanılama raporu GitHub hesabı olmadan gönderilir: tray Tanılama ▸ ya da Ayarlar'dan "Gönder…"; rapor önce Not Defteri'nde görünür, onaylanırsa geliştiriciye gider ve herkese açık olmaz. IP adresleri ve Claude hesap kimliği de maskelenir (ADR-0076)

### Değişti
- AI balonu başlığı worktree'nin rastgele adı yerine gerçek proje adı; projesiz oturumda oturum başlığı (ADR-0071)
- AI balonu ikiye ayrıldı (ADR-0070): "çalışıyor" ile bekliyor / hata / bitti ayrı balonlarda, ikincisi hep tıklanabilir; çakışırlarsa üst üste dizilir. Başka bir oturum çalışırken biten oturumun balonu artık gizlenmiyor
- Claude çalışırken tray CPU kullanımı dörtte üçten fazla azaldı: yanıp sönmede yalnız simge güncellenir, yeri değişmeyen bloklara dokunulmaz (ADR-0072)
- "Çalışıyor" balonu tam ekran uygulamanın üstünden ≤ ~1 s'de kalkar (ADR-0072)
- `lowmon-hook` plan adımlarını (`plan`, `step`) ve Antigravity `arg_keys` alanını iletir; tray hook iletisi sınırı 2048 → 4096 bayt
- Canlı sekmesindeki token raporu yalnız eklenen satırları okur: 42 MB'lık etkin oturumda 129 → ~9 ms
- Claude Code hook'u kabuk açmadan çalışır: araç çağrısı başına ~70 ms daha az işlemci (Claude Code ≥ 2.1.139; kurulu olanlar kendiliğinden yenilenir, ADR-0074)
- Claude Code hook'ları ek girişlere de kurulur (`~/.claude-<ad>`, menüden "yeniden kur"); LowMonitor kaldırılınca hook girdileri silinir (ADR-0074)
- Ayrıntılı AI balonunda uzun adım iki tur kayar, sonra kesik durur; PC başında 5 dk kimse yoksa yanıp sönme ve kayan yazı durur (ADR-0075)
- Birden çok oturum çalışırken de kayan yazı iki turda durur; balon oturumlar arasında gidip geldikçe baştan başlıyor, hiç durmuyordu
- Fare hareket ederken ses tekerleği kancası daha az işlemci harcar: 1000 Hz farede 32,6 → 1,7 ms/s, 125 Hz'de 5,8 → 1,8 (`lowvolume` 0.1.2). Taskbar'a girişten sonraki ilk ~50 ms'de tekerlek yakalanmayabilir

### Kaldırıldı
- Tanılama raporunu GitHub issue taslağı olarak gönderme; yerini "Gönder…" aldı (ADR-0076)

### Düzeltildi
- "Çalışıyor" balonu solmuyor, solma zamanı güncelleme denetimini tetikliyor ya da iptal ediyordu (aynı zamanlayıcı kimliği)
- Arayüzde servis ayarını yeniden yükleme, servis reddetse de başarılı görünüyordu
- Disk dolunca yazılamayan blok atılıyor, o günün sonraki kayıtları okunamaz oluyordu; blok artık bekletilip yeniden yazılır
- Gün dönümünde yeni günün dosyası önceden varsa (yarım oluşturma, saat düzeltmesi) servis yeniden başlayana kadar kayıt duruyordu
- Uyku, duraklama ya da dolu disk UTC gün dönümünü (TSİ 03:00) aşınca boşluk kaydı yazılmıyor, alarm süreleri sıfırlanmıyordu
- Disk yazma hatasında dakikada bir örnek kayboluyordu
- İstemci kuyruğu doluyken servis yanıtı düşüyor, istemci süresiz bekliyordu
- Saklama: özet dosyası diske inmeden ham dosya silinmez
- Claude masaüstü Microsoft Store (MSIX) paketiyle kuruluyken balona tıklama, ek profilin (`Claude-<ad>`) oturumunu bulamayıp varsayılan profili açıyordu
- Aynı Claude hesabının iki girişinden biri geçersizleşince (`OAuth yenileme: HTTP 400`) hesap bloğu, diğer giriş çalışsa da hatada kalıyordu; veri artık çalışan girişten gelir
- `config.toml` bozuk ya da okunamazken PC yeniden başlarsa, `total_days` daha uzun ayarlı olsa da 30 günden eski kayıtlar siliniyordu; artık ayar düzelene dek silme durur (ADR-0073)
- Bilgisayar saati bir aydan fazla ileri kaçınca bütün geçmiş silinebiliyordu; saat geri alınınca da yeni örnekler gelecekteki günün dosyasına yazılıp Geçmiş'te görünmüyordu (ADR-0073)
- Elektrik kesintisinden sonra "bozuk bölüm bulundu" uyarısına yol açabilen yazma sırası (blok artık önce diske iner)
- PC açılışındaki boşluk CSV'de hep "duraklatıldı" yazıyordu
- Yenilenen Claude girişi diske yazılamazsa kayboluyor, hesap yeniden `/login` istiyordu; artık bellekte tutulur, yazılabilince dosyaya geçer. Ayar değişirken aynı giriş iki kez yenilenmez
- `taskbar.toml` o anda okunamıyorsa menüden yapılan seçim bütün taskbar ayarlarını siliyordu
- Oturum açılışında tray simgesi eklenemezse bir daha görünmüyordu
- Güncelleme sihirbazı iptal edilince tray yeniden başlayana dek güncelleme yapılamıyordu
- Ayar değişince süren sıcaklık alarmı kapanıp yeniden çalıyordu; gösterge yeniden kurulunca AI balonu kayboluyordu
- Arayüzden telefon portu değişince arayüz eski porta bağlanmaya çalışıyordu
- AI sekmesinde yalnız alt ajanlar çalışırken harcanan token eksik sayılıyordu
- Saat geri alınınca AI kotaları yenilenmiyordu; `agy` hatası menüde "0 dk önce" diye gizleniyordu
- 3 s'den uzun örnekleme aralığında servis ayarı uygulansa da "servis yeniden yüklemedi" deniyordu
- İzleme duraklatılmışken `/v1/info` isteği LAN sunucusunu kilitliyordu; artık 1,5 s sonra 503 döner
- Esc ile kesilen Claude turu 10 dk "çalışıyor", izin istemindeyse 60 dk "girdi bekliyor" kalıyordu (Claude Code ≥ 2.1.335, ADR-0074)
- Claude soru sormuşken arka plandaki alt ajan "bekliyor" durumunu ve telefon alarmını siliyordu
- Süren sıcaklık / "girdi bekliyor" alarmı arayüz ya da telefon bağlanınca listeden siliniyordu
- Kilitli tek dosya gece bakımını yarıda kesiyordu; bakım sırasında yapılan geçmiş sorgusu tümden hata veriyordu
- Token dosyası bir an okunamayınca bütün LAN istemcileri düşüyordu
- Elektrik kesintisinde ayar, token ve anahtar dosyaları sıfır dolu kalabiliyordu (yazılan artık önce diske iner)
- Disk tutamacı sürekli açık kaldığından Windows USB belleği "Güvenle kaldır"ı reddedebiliyordu (USB ile denenmedi)
- Bozuk `deck.toml` ilgisiz ayarların kaydını engelliyordu; başka programın kullandığı port artık kaydedilmez
- `taskbar.toml`'da elle çok satıra bölünmüş liste menüden değiştirilince dosya bozuluyordu
- Ağ değişince (Wi-Fi kesilmesi, yeni IP) tray donabiliyordu: gösterge duruyor, telefon bağlanamıyordu (ADR-0075)
- Claude izin beklerken başka bir ajanın aracı "bekliyor" durumunu ve telefon alarmını siliyordu; reddedilen soru da takılı kalmaz (ADR-0075)
- Sunucunun reddettiği Claude girişi sürekli yeniden deneniyordu; geç gelen yenileme yanıtı girişi düşürebiliyordu (ADR-0075)
- Terminalde ek girişle (`CLAUDE_CONFIG_DIR`) açılan oturum yanlış hesabın bloğunda görünüyordu
- Hook'lar yalnız ek girişte kuruluyken menü ve arayüz "kurulu değil" diyordu; sembolik bağ olan `settings.json` düz dosyaya dönüşmez
- Ses çıkış aygıtı kalmayınca telefonda eski aygıt görünüyordu
- Boş `config.toml` arayüzde varsayılan ayar gibi görünüyordu; artık hata gösterir
- `install.ps1`, LAN kapalıyken de telefonun güvenlik duvarı kuralını siliyordu
- Çok süreçli PC'de sınırı aşan kayıt bloğu günün kalanını okunamaz yapabilirdi; blok artık erken yazılır
- Saat gün içinde geri alınınca alarm süreleri yanlış sayılıyordu
- Uzun örnekleme aralığında gece bakımı hiç çalışmayabiliyordu; artık geçen süreye bakılır
- İlk kurulumda izin yazılamazsa şifreleme anahtarı kısıtsız dosyada kalıyordu

### Güvenlik
- Telefon portu: kimliğini doğrulamamış bağlantı sayısı sınırlı (toplam 16, IP başına 4) ve Hello için toplam 5 s; önceden sınırsızdı

## [1.6.1] - 2026-12-15
### Eklendi
- Gemini (Antigravity) kotası (ADR-0064): Antigravity açıkken yerel `127.0.0.1` RPC'den model havuzları (`Gemini`, `Claude / GPT` …) taskbar'da ayrı blok (birden çoksa harf rozeti) ve AI sekmesinde "Antigravity" kartı. Dış ağ isteği yok; Gemini CLI (`cloudcode-pa`) okunmaz
- Antigravity CLI (`agy`) desteği (ADR-0065): masaüstü Antigravity kapalıyken `agy` çalışıyorsa kota `agy usage` ile okunur (`refresh_sec` başına en çok bir kez, pencere açmadan)
- Antigravity taskbar simgesi, 4-renk çalışma dalgası ve etkinlik balonu (ADR-0066): `64×64` logo maskesi (`antigravity.a8`), çalışırken 4 çizim/sn logo renk akışı, bekliyor/hata/bitti renkleri ve `~/.gemini/config/hooks.json` üzerinden etkinlik balonu (`lowmon-hook` camelCase + `PreToolUse`/`ask_question` `decision` ve 8+8 KB okuma desteği; tray menüsü ve Ayarlar'dan tek tıkla kurulum)
- Antigravity havuz filtresi ve `lowmon-ui` alt sekmeleri (ADR-0066): `taskbar.toml` `[ai]` altında `antigravity_gemini` / `antigravity_claude_gpt` ve `rotate_sec`; AI sekmesinde `Claude` · `Antigravity` · `Codex` alt sekmeleri ve Ayarlar ▸ AI kullanımı altında `Antigravity` bölümü

### Düzeltildi
- Antigravity yerel RPC başlıklarındaki sondaki NUL (`WinHTTP 87` hatası) kaldırıldı (`wide_header`)
- Gemini blokları veri gelse de hep soluk ("eski") çiziliyordu

### Değişti
- Arayüz sekmesi "Claude" → "AI"; taskbar sağlayıcı etiketi "Gemini" → "Antigravity" (`taskbar.toml` anahtarı geriye uyum için `"gemini"` kalır)

### Güvenlik
- serde_json 1.0.154 → 1.0.157 (RUSTSEC-2026-0649, -0650, -0659), url 2.5.8 → 2.5.9 (RUSTSEC-2026-0592); geri çekilmiş serde / pin-project-lite sürümleri güncellendi

### Altyapı
- GitHub Actions: PR denetimi (fmt, clippy, test, cargo-deny), haftalık güvenlik / lisans taraması, release notlarında SHA-256 + boyut farkı (ADR-0063)

## [1.6.0] - 2026-12-13
AMD masaüstünde HWiNFO'suz CPU °C (ADR-0061, katkı: @poyrazwq579, PR #116).
### Eklendi
- CPU °C (ADR-0061): termal bölgesi olmayan AMD Zen kartlarda PawnIO kuruluysa (pawnio.eu) servis Tctl'yi okur; HWiNFO'nun açık olması gerekmez. Okuma yalnız taskbar göstergesi açıkken yapılır. PawnIO yoksa davranış değişmez. Not: PawnIO aygıt izni (servis SID'i) şimdilik elle verilir, kurucu vermiyor. Katkı: @poyrazwq579

## [1.5.1] - 2026-12-13
İki Claude profiliyle kullanım düzeltmeleri, kalıcı "bitti" balonu (ADR-0060).
### Değişti
- "Bitti" / "hata" balonu artık 30 sn sonra solmuyor, tıklanana dek kalıyor (ADR-0060)

### Düzeltildi
- Güncelle'ye ikinci kez basınca setup yeniden indirilip açık dosyanın üzerine yazılmaya çalışılıyor, hata veriyor ve iki setup açılıyordu: setup başlayınca durum "kurulum başlatıldı", menü düğmesi gri; UAC iptal edilirse yeniden denenebilir
- Aynı Claude hesabına giden iki giriş (ör. `.claude` ve `.claude-personal`) taskbar'da iki ayrı blok olarak aynı yüzdeyle görünüyordu: aynı hesabın girişleri tek blok, adı özel klasörünki (`personal`)
- Birden çok Claude bloğunda etkinlik simgesi yalnız son olay gelen oturumun bloğunda yanıyor, iki hesap çalışırken bloklar sırayla yanıp sönüyordu: her blok kendi hesabının oturumlarıyla, hepsi aynı anda
- İkinci Claude masaüstü profilindeki (`%APPDATA%\Claude-<ad>`) oturumun balonuna tıklayınca varsayılan profilde yeni oturum açılıyordu (`claude://` bağlantısı hep varsayılan profile gider): bağlantı o profilin penceresine verilir, oturum açılır
- Tray yeniden açıldıktan sonra çalışmakta olan iş hesabı oturumu kişisel hesabın bloğunda yanıyor, balon da orada çıkıyordu (hook org'u yalnız istem / bitiş olaylarında yollar): oturumun bilinen hesabı hatırlanır; `session-org.txt`'de org'suz satır bilinen org'u silmez

## [1.5.0] - 2026-12-13
Tüm Claude hesapları aynı anda (ADR-0059), Claude sekmesi, Canlı'da token tüketimi ve limit tahmini.
### Eklendi
- İsteğe bağlı: birden çok Claude Code girişi varsa taskbar'da her hesap ayrı Claude bloğu, simgede hesap rozeti (görünen adın baş harfi); etkinlik balonu çalışan oturumun hesabının bloğundan çıkar (Ayarlar ▸ AI kullanımı ▸ "Tüm Claude hesaplarını göster", `ai.toml` `all_accounts`, varsayılan kapalı; ADR-0059); Claude sekmesinde (eski adı AI) üstte hesap seçici ile token harcaması hesaba göre; hesaplar yeniden adlandırılabilir (`ai.toml` `[account_names]`)
- Canlı AI bandında token tüketimi (token/dk, bugün) ve limite kalan süre tahmini (oturum: son 1 sa, hafta: son 24 sa yüzde artışından; sıfırlanma önce geliyorsa "sıfırlanmaya dek yeter")

## [1.4.5] - 2026-12-13
Yeni PC arayüzü (ADR-0054, ADR-0055), kurulum profilleri (ADR-0058), toplu sonlandırma (ADR-0057), alarm kapatma (ADR-0056).
### Eklendi
- Kurulum sade sorularla (ADR-0058): Temel / Claude kullanıcısı / Telefonlu / Tam profili, telefon / Claude / bildirim / sürüm haberi soruları; bileşen listesi "Gelişmiş" altında. Güncellemede mevcut seçimler işaretli gelir. Kurulmayan telefon / AI bölümü tray menüsünde ve arayüzde gri
- PC arayüzü baştan yapıldı (ADR-0054): sol menü (dar pencerede simge rayı), sistem teması ve vurgu rengi, kart düzeni; Olaylar'da filtre + arama, Geçmiş'te tekerlekle yakınlaştırma + kaydırma, Süreçler'de ada göre gruplama + ayrıntı paneli
- AI sekmesinde token harcaması: bugün / bu hafta / son 1 saatin hızı, model başına yığılmış sütun
- Ayarlar sayfası (ADR-0055): tray menüsündeki ayar ve eylemler arayüzden de yönetilir (Windows ile başlat, bildirimler, gösterge hücreleri, AI sağlayıcıları / hook'lar, telefon, ses tekerleği, güncelleme, tanılama); anında doğrulama, kaydedilmemiş değişiklik çubuğu
- Sol menü ve ayar kategorileri üzerinde fare tekerleğiyle gezinme
- Klavye: `Ctrl+1…6` sekme, `Ctrl+F` arama, `Esc` geri / panel kapat
- Pencere boyutu, konumu ve son sekme hatırlanır
- Canlı açılınca ve küçültmeden dönünce son 5 dakika servis kaydından gelir
- Canlı ve Geçmiş'te ortak imleç: bir grafikte gezerken tüm kartlarda o anın değeri ve sıcaklığı
- Grafiklerin altında zaman ekseni; Geçmiş'te bakılan aralığın süresi ("8 sa 20 dk")
- CPU / GPU / disk kartlarında sıcaklık (ayrı sıcaklık kartı yok); Canlı ve Geçmiş grafiklerinde imleçteki anın sıcaklığı; karta tık metriği Geçmiş'te büyük açar
- Süreçler: satırdan doğrudan sonlandırma, grup başlığından hepsini sonlandırma (tek UAC), ayrıntı için ayrı bilgi düğmesi; kritik sistem süreçleri ve `svchost.exe` grubu korunur (ADR-0057)
- Aktif alarmları elle kapatma: alarm bandında ✕, Olaylar ▸ Kapat, tray ▸ Bildirimler (ADR-0056)
- Taskbar sistem göstergesi özelleştirme (ADR-0053): tray > Göstergeler > "Sistem göstergesi hücreleri" (CPU %, CPU °C, GPU %, GPU °C, bellek, disk °C, ağ ↑ / ↓) ve "Boyut" (8 / 9 / 10,5 / 12 pt); `taskbar.toml` `[sys] show_*`, `font_pt`
### Değişti
- Claude balonu daha saydam; bekliyor / bitti / hata durumunda tıklanınca oturumu açar, çalışırken tıklama arkaya geçer; bitti / hata 30 sn sonra solar (ADR-0053, ADR-0056)
- Başlat menüsü kısayolu: tray kapalı ya da askıdaysa yalnız tray'i açar; tray çalışıyorsa arayüzü açar
### Düzeltildi
- Tray'den eklenen telefon güvenlik duvarı kuralı, kurulumda ağ kapalı seçilmişse güncellemede siliniyordu
- Güncelleme ve diğer tray iletileri pencerelerin arkasında kalıyordu: en üstte, arayüzün bulunduğu ekranda açılır
- `firewall` / `uac` alarmı pencere kapandıktan sonra takılı kalabiliyordu: istem süreci her örneklemede denetlenir (ADR-0056)
- Uykudan dönüşte / çözünürlük değişiminde (tam ekran oyun) Windows taskbar'ının donup kapanması (explorer `AppHangXProcB1`, lowmon-tray'i bekliyordu): gösterge uykuda ve ekran değişiminde taskbar'dan sökülür, durulunca geri kurulur; gönderilmiş mesajlar artık göstergeye doğrudan dokunmuyor
- Tray'in ara sıra çökmesi (0xc0000409): Claude Code hook mesajı gösterge çizimi sürerken gelince `RefCell` paniği; panikler artık `deck.log`'a yazılır
- Askıdaki tray yeni kopyayı engelliyordu: yeni kopya askıdakini sonlandırıp devralır, çalışan kopyaya ikon / göstergeyi yeniden kurdurur

## [1.4.4] - 2026-12-08
Uygulama simgesi (ADR-0050), Claude durum renkleri (ADR-0051), aktif Claude hesabı (ADR-0052).
### Eklendi
- Claude durum renkleri (ADR-0051): AI bloğundaki Claude simgesi çalışırken sarı↔beyaz yavaşça (2 s) yanıp söner, girdi beklerken turuncu, hatada (API: `StopFailure`, araç: `PostToolUseFailure`) kırmızı, bitince yeşil (balon kenarı yeşil, yazı beyaz).
- "Bitti" / "hata" balonu kendiliğinden kapanmaz; balona tık her durumda ilgili oturumun penceresini öne getirir ve bitti/hata kaydını kapatır. Claude masaüstü oturumlarında tık o oturumu açar (`claude://code/continue`).
- Kurulu Claude Code hook'ları tray açılışında yeni olay listesine güncellenir.
- AI göstergesi aktif Claude hesabını izler (ADR-0052): son yazılan oturumun org'u (`CLAUDE_CODE_ORGANIZATION_UUID`); ikinci hesap için ek Claude Code girişi (`CLAUDE_CONFIG_DIR=%USERPROFILE%\.claude-work claude` → `/login`), tray uyan token'ı seçer; uyan giriş yoksa gri `—`. Aktif hesap yeniden açılışta korunur. Menü durum satırında aktif org; ek girişlerin CSV'si `usage-YYYY-MM-<org8>.csv`.
- AI bloğunda simge kısa metinde (`S —`) metnin hemen solunda.
- Uygulama simgesi (ADR-0050): `assets/lowmonitor.ico` `LowMonitor.exe`, `lowmon-tray.exe`, `lowmon-ui.exe` ve kurucuya gömülü; üretici `scripts/make-icon.ps1`.

## [1.4.3] - 2026-12-08
Issue #101 (ADR-0048) ve Başlat menüsü başlatıcısı (ADR-0049).
### Eklendi
- Başlat menüsünde "LowMonitor" (`LowMonitor.exe`): tray'i, kurulumda LAN açıldıysa `lowmon-net`'i ve arayüzü açar; servis durmuşsa uyarır. Windows 11 kategori görünümündeki yerini Windows seçer
- CPU °C: ACPI termal bölgesi olmayan kartlarda (çoğu AMD masaüstü) HWiNFO açıksa ve "Shared Memory Support" etkinse paylaşılan bellekten okunur (`CPU (Tctl/Tdie)`, yoksa `CPU Package`). HWiNFO ücretsiz sürümde bellek 12 saatle sınırlı. Katkı: @poyrazwq579
- "Bekliyor" balonuna tıklayınca o Claude Code oturumunun penceresi (Windows Terminal / VS Code / Claude) öne gelir (hook'ları yeniden kurmak gerekmez; güncellemeden sonra açık Claude Code oturumları yeni `lowmon-hook.exe`'yi bir sonraki olayda kullanır)
- Hook kurulumundan sonra AI bloğunun üstünde 10 s'lik deneme balonu
- `taskbar.toml` `[ai] bubble_pt`: balon yazı boyu (yoksa `font_pt`)
### Değişti
- AI sorgu hatası tray tooltip'inde `⚠ <hata>` olarak görünür; OAuth giriş hatasında AI bloğunun simgesi turuncu olur ve menüde "terminalde `claude` çalıştırın" ipucu çıkar
### Düzeltildi
- `build.rs`: manifest yolu derleme anında sabitlenmiyor (repo taşınınca link hatası)

## [1.4.2] - 2026-12-01
Codex kullanımı taskbar'da, dar sütun boşluğu, code review güvenlik / kararlılık düzeltmeleri. Gemini (Antigravity) bu sürümde yok: yerel RPC CSRF belirteci istiyor ve belirteç komut satırında değil (ADR-0047).
### Değişti
- Taskbar bloklarında sütunlar arası boşluk 10 px → 4 px; `taskbar.toml` `col_gap_px` ile ayarlanır
### Eklendi
- Codex kullanımı (ADR-0047): `[ai] providers`'a `codex` eklenince yüzdeler Codex'in yerel `~\.codex\sessions\…
ollout-*.jsonl` dosyasından okunur (belirteçsiz, ağsız); pencere ≤ 12 sa → `S`, ≥ 1 gün → `W` (ücretsiz planda 30 günlük pencere `W`'de görünür). Belgesiz biçim: alan adı değişirse gri `—`
### Düzeltildi
- Güncelleme: indirilen kurulum dosyası UAC'den önce yalnız-okuma paylaşımıyla açık tutulup SHA-256'sı yeniden doğrulanır (doğrulama ile onay arasında dosya değiştirilemez)
- Servis: UAC/güvenlik duvarı izleme aynı PID'yi yinelemez ve ölü PID kayıtlarını temizler (kaçan ETW kapanış olayı alarmı takılı bırakmasın); `has_image` heap ayırmaz
- Servis: pipe yazıcısı hata verince bağlantı kesilir (okuyucu ölü boruda sonsuz beklemez, istemci yuvası boşalır)
- Tanılama: kullanıcı adı büyük/küçük harf duyarsız maskelenir
- Ağ sunucusu: `tokens.bin` yalnız token isteyen yollarda okunur

## [1.4.1] - 2026-11-29
AI göstergesi sağlayıcı altyapısı, UI metinleri taskbar biçiminde, tanılama ve atomik yazım düzeltmeleri.
### Eklendi
- AI göstergesi sağlayıcı altyapısı (ADR-0046): `taskbar.toml` `[ai]` `providers` (varsayılan `["claude"]`), `mode` (`side` yan yana / `rotate` dönüşümlü), `rotate_sec`; tray menüsü "AI kullanımı ▸" altında görünüm ve Claude / Codex / Gemini onay kutuları. Codex ve Gemini veri okuyucusu henüz yok (gri `S —` / `W —`, ADR-0047)
### Düzeltildi
- Taskbar: simge kare boyutu blok yüksekliğiyle sınırlandı (büyük `font_pt` + dar taskbar'da bitmap dışına yazma riski); `[ai] rotate_sec` taşması; `[ai] # yorum` başlığı da bulunur
- Tanılama raporu maskelemesi daraldı: yalnız sır *değeri* taşıyabilen satırlar çıkar (`token = …`, `Authorization`, `Bearer`, `sk-ant-`); "OAuth token yenilendi" gibi satırlar artık raporda kalır (ADR-0043)
- `tokens.bin` ve servis `state.bin` atomik yazılır (geçici dosya + `ReplaceFileW`, ortak `lowmon-core::fs::write_atomic`)
### Değişti
- Otomatik (günlük) güncelleme denetimi yalnız MAJOR.MINOR sürümlerini (v1.5, v1.6 …) duyurur; yama sürümleri elle denetimle görünür
- `lowmon-ui` Canlı/geçmiş metinleri taskbar biçimine geçti: hız `22.6 KB/s` (K/M/G kalktı), ağ `↑: … ↓: …`, yüzdeler `15 %`, RAM `88 %  (7.1 / 16 GB)`; hız biçimi ortak `lowmon-core::fmt::rate`
- AI taskbar göstergesi hep görünür: veri yoksa gri `S —` / `W —` (`[ai] enabled = false` hâlâ gizler); etiketler `S` / `W` (TR + EN); satırların solunda Claude kıvılcım simgesi (renksiz: canlıyken metin rengi, eski/veri yokken gri) (ADR-0045)

## [1.4.0] - 2026-11-27
Telefondan PC güç komutları (LowDeck), AI balonu solması, tray ikon paleti, servis bellek düzeltmesi.
### Eklendi
- Telefon sunucusu: LowDeck'ten **uyku / kapat / yeniden başlat** (+ iptal). Kapat ve yeniden başlat 10 sn geri sayımla (Windows bildirimi) başlar, telefondan iptal edilebilir; UAC gerekmez. `deck.toml` `power = false` ile kapatılır (yoksa açık). Gerekli LowDeck sürümü: güç düğmeli APK (LowDeck ADR-0012) (ADR-0044)
### Değişti
- Claude etkinlik balonu 10 sn değişmezse solup kaybolur; "Yanıt bekliyor" balonu solmaz, yeni olay balonu geri getirir (ADR-0034 eki)
- Tray ikonu uygulama paletine geçti: çubuklar tema renginde (koyu temada beyaz, açıkta koyu), ≥%75 amber, ≥%90 kırmızı; eski yeşil/mavi kaldırıldı
### Düzeltildi
- Servis: UAC / güvenlik duvarı izleme ETW oturumu varsayılan (çekirdek başına) tamponlarla açılıyordu; Private Bytes 2,6 → ~5 MB'a çıkmıştı (3 MB bütçesi). Tampon 4 KB × 2–4

## [1.3.0] - 2026-11-24
Kurulumda gizlilik tercihleri, gruplu tray menüsü, GitHub'dan güncelleme, Tanılama ve v1.2.2'deki explorer kilitlenmesi düzeltmesi. **v1.2.2 yayından kaldırıldı, kurmayın; v1.2.3 hiç yayınlanmadı.**
### Eklendi
- Setup'ta "Gizlilik ve ağ" görevleri (temiz kurulumda, hepsi varsayılan KAPALI): telefon sunucusu + yerel ağ, alarm balonları, güncelleme kontrolü. LAN kapalıyken deck yalnız loopback dinler, firewall kuralları eklenmez (`lowmon-svc install --no-lan`). Tercihler `%APPDATA%\LowMonitor\tray.toml`; mevcut kurulumlar güncellemede değişmez (ADR-0041)
- Tray menüsü gruplandı (Göstergeler, Bildirimler, Telefon, AI, Ses, Güncelleme); kalıcı anahtarlar: Alarm balonları, Telefon ▸ Yerel ağda dinle (yeniden başlatmadan loopback ↔ LAN), Güncelleme ▸ Otomatik denetle (ADR-0041 eki)
- GitHub'dan güncelleme: açılıştan 60 sn sonra ve 24 saatte bir sürüm denetimi, menüde "GitHub'dan güncelle…" (onay → indir → SHA-256 doğrula → setup); sessiz kurulum yok (ADR-0042)
- Tanılama ▸ menüsü: rapor oluştur (sürüm, Windows, servis, ayarlar, son loglar; token satırları çıkarılır, kullanıcı adı maskelenir), Log klasörünü aç, "Raporu GitHub'a gönder" = panoya kopyala + hazır başlıklı issue taslağı (kullanıcı kendi hesabıyla yapıştırır; ADR-0043)
### Düzeltildi
- v1.2.2: Win11 widget algılaması (UI Automation) tray'in UI thread'inde çalışıyordu; taskbar sola hizalıyken explorer kilitlenebiliyordu (`AppHangXProcB1`). UIA artık ayrı worker thread'de; tray hiç beklemez (ADR-0040 düzeltmesi)
- Ses ▸ Ayar dosyasını aç: dosya yoksa Not Defteri boş açılıyordu; artık yorumlu varsayılan şablon yazılır

## [1.2.2] - 2026-11-23 (yayından kaldırıldı: explorer kilitlenmesi, 1.3.0 düzeltti)
Win11 Widget düğmesiyle taskbar göstergesi çakışması düzeltmesi.
### Düzeltildi
- Win11 taskbar sola hizalı + Widget'lar açıkken gösterge hava durumu düğmesinin üstüne biniyordu; düğme UI Automation ile bulunur, gösterge onun soluna yaslanır. Ortalı taskbar, widget kapalı ve Win10'da UIA hiç yüklenmez (ADR-0040)
### Eklendi
- `docs/destek/`: uzak PC için salt-okur tanılama betiği `lowmon-diag.ps1` + Claude talimatı

## [1.2.1] - 2026-11-22
İkincil taskbar'da ses tekerleği düzeltmesi ve kod temizliği.
### Düzeltildi
- Taskbar tekerleği → ses, %100 dışı ölçekli (ör. %125 ikincil) monitörün taskbar'ında çalışmıyordu; `lowvolume` v0.1.1 (hook callback'inde DPI bağlamı)
### Değişti
- Tekrar eden kod birleştirildi (davranış aynı): süreç taraması `lowmon_core::procs` (svc Top-N + deck/ui Süreçler), `lowmon_core::time::now_ms`, tarih hesabı `civil`, tek `wide()` / toplam RAM okuması, `json::str_member`/`num_member`, tray `settings.json` yazımı `write_atomic`

## [1.2.0] - 2026-11-22
Taskbar tekerleğiyle ses kontrolü (lowvolume) ve Claude balonu düzeni.
### Eklendi
- Taskbar üstünde fare tekerleği → sistem sesi (Windows ses göstergesiyle), tray menüsünde "Ses (taskbar tekerleği) ▸"; `lowvolume` v0.1.0 kütüphanesi tray sürecinde, ayar `lowvolume.toml`. Standalone `lowvolume.exe` çalışıyorsa çakışmaz (ADR-0039)
### Değişti
- Claude balonu 3 satır: proje adının ilk 2 kelimesi / durum / kısa ayrıntı (≤ 32 karakter); tek satırdaki uzun proje adı balonu taşırıyordu

## [1.1.0] - 2026-11-20
Çoklu telefon, güvenlik istemi bildirimleri (UAC, güvenlik duvarı), Claude etkinlik ayrıntısı ve tek setup exe.
### Eklendi
- Tek setup exe (Inno Setup): `LowMonitor-Setup-<sürüm>.exe`, bileşenler açıklamalı ve varsayılan seçili, tray + taskbar zorunlu; kaldırma Windows "Uygulamalar"dan, `%ProgramData%` verisi korunur (ADR-0038)
- Claude Code balonu 2–3 satır: proje adı (`cwd`), güvenli özet (Bash açıklaması, dosya adı, desen; komut ve tam yol yok), diğer oturum sayısı (ADR-0034 eki)
- Claude girdi bekleyince (izin istemi, soru) `Claude.Input` alarmı: telefon alarm bandı + perde, LM UI alarm bandı
- Güvenlik duvarı izni penceresi bildirimi: aynı ayar (`[events] uac`) açıkken `PickerHost.exe` → `firewall` alarmı (telefon, tray, Geçmiş). Ayarlar etiketi "Güvenlik istemlerini bildir" (ADR-0037 eki)
- UAC istemi bildirimi: `config.toml` `[events] uac = true` iken servis ETW (Kernel-Process) ile `consent.exe`'yi izler; istem açıkken `uac` alarmı (Geçmiş, tray balonu, telefon alarm bandı / perde). Varsayılan kapalı; yalnız bildirim. `lowmon-ui` Ayarlar ▸ servis ayarlarında onay kutusu, servis yeniden başlamadan uygular (ADR-0037)
- Çoklu telefon: `lowmon-deck` LAN yuvası ≤ 4 telefonu aynı anda tutar; aynı IP'den yeniden bağlanan eski oturumunu kapatır, 5. reddedilir. Tray menüsünde bağlı telefon adları virgülle (ADR-0036)

## [1.0.0] - 2026-11-19
İlk sürüm: servis, tray, `lowmon-ui`, `lowmon-net`, telefon sunucusu (LowDeck v1.0.0 ile), taskbar göstergeleri, Claude kullanımı. Nihai 24 saat kabul soak'u bu sürümden sonra (TODO.md).
### Eklendi
- Tray sıcaklık alarmı: CPU/GPU `temp_warn_c`, disk `disk_warn_c` aşılınca deck'e `Temp.CPU|GPU|Disk` olayı, 3 °C altında temizlenir; telefon olaylara aboneyken sensörler okunur (LowDeck perdesi bu olaylarla açılır) (#69)
- Tray menüsü: "Taskbar: sistem göstergesi" / "Taskbar: AI göstergesi" aç-kapa (`taskbar.toml` `[sys|ai] enabled`, yorumlar korunur) (#68)
- Tray IP değişimini izler (`NotifyUnicastIpAddressChange`): `deck.toml` `bind` IP'si kaybolunca telefon dinleyicisi şu anki LAN IP'sine geçer, eski IP geri gelince ona döner (#67)
- README İngilizce + `README.tr.md`
- `lowmon-deck`: telefondan PC AI ayarı (LowDeck ADR-0010): `QueryAiConfig` / `SetAiConfig` → `ai.toml` (dil, sorgu aralığı, kimlik, CSV, rapor oturumu); yalnız değişen anahtar yazılır, tray yeniden yükler. `toml_edit` yazma çekirdeği `lowmon-ui`'dan deck'e taşındı (`tomlw`)
- `lowmon-deck` telefona lowmon-ui verileri (LowDeck ADR-0009, proto v4 içinde): süreç listesi (`TOPIC_PROCS`, ilk 50, sıralama/süzgeç sunucuda, abone yokken tarama yok), süreç sonlandırma (`Kill`, CreationTime + korumalı liste; yetki = token, UAC yok), sıcaklık/GPU geçmişi (`QueryTempHistory`, `sensors.bin`), AI raporu (`QueryAiReport`, 100 kova + ilk 8 grup + 20 oturum). Süreç tarama/sonlandırma kodu `lowmon-ui`'dan deck'e taşındı, arayüz aynı kodu kullanır
- `lowmon-ui` Geçmiş: CPU kartında °C çizgisi, yeni GPU kartı (% + °C), disk başlığında aralığın en yüksek °C'si; hover ort + max gösterir. Tray sensör iş parçacığı dakikalık ort + max'ı `%LOCALAPPDATA%\LowMonitor\sensors.bin`'e yazar (7 g sabit halka, 197 KiB; ADR-0035)
- `lowmon-ui` Canlı: CPU kartında sıcaklık çizgisi (°C), yeni GPU kartı (% + °C), disk kartı başlığında en sıcak disk °C. Kaynak tray sensörleri; deck yeni `TOPIC_SENSORS` konusuyla yayınlar (telefon da abone olabilir). Tray sensör iş parçacığı taskbar ızgarası kapalıyken de abone varsa çalışır (ADR-0033 Faz 4a, LowDeck #30)
- `lowmon-ui` Ayarlar sekmesi: `ai.toml`, `taskbar.toml`, `deck.toml` formu; yalnız değişen anahtar yazılır (yorumlar korunur), değerler doğrulanır, kaydedince tray yeniden yükler. Servis ayarları sonraki partide
- `lowmon-ui` servis ayarları: Ayarlar ▸ "Servis ayarlarını düzenle (yönetici)" → UAC → `lowmon-ui --service-settings`; örnekleme (`interval_ms`, `topn_every`, `topn_count`) ve saklama (`raw_days`, `total_days`) `config.toml`'a yerinde yazılır, servis `ReloadConfig` ile yeniden başlamadan uygular. `lowmon-elev` planı kaldırıldı (ADR-0030 eki)
### Düzeltildi
- Ayarlar: değişen anahtarın üstündeki yorum satırı siliniyordu (`toml_edit` `insert` anahtar süsünü atıyor → yerinde değiştirme)
- `lowmon-ui` testleri: dil süreç genelinde; paralel testler birbirinin dilini değiştirip ara sıra düşüyordu (kilit)
### Değişti
- `lowmon-ui` AI sekmesi: seçili görünümde kullanılmayan gruplar listeden kaybolmaz, gri kalır; LİMİT grafiğinde fareyle tarih-saat + oturum / hafta %
- `lowmon-ui` üst çubuk: Ayarlar sekmesi yerine sağ üstte ⚙; "Connected" yazısı yalnız sorun varken (ya da noktanın üzerine gelince) görünür. Olaylar her satırda okunur açıklama gösterir; Geçmiş'te aralık seçici grafiklerin altına taşındı
- `lowmon-ui` grafikleri: fareyle üzerine gelince dikey çizgi + kutucuk; Canlı'da saat + değer(ler), Geçmiş'te kova aralığı (dakikadan kısa kovada saniyeli, 7 g'de tarihli) + ort/max, RAM, R/W, ↓/↑
- Taskbar AI göstergesine sol tık artık raporu açar (önceden: şimdi yenile; menüde duruyor)
- `lowmon-ui` `release-ui` profiliyle (`opt-level = "s"`) derlenir: exe 10,5 → 8,9 MB; `install.ps1` `-UiSrc target\release-ui`
- Tray "Arayüzü aç": `UiExe` kaydı var ama exe yoksa (taşınmış/silinmiş) menü pasif ve etiket nedeni söyler; önceden tıklama sessizce boşa gidiyordu
### Eklendi
- Tray "AI kullanımı ▸ Claude Code hook'larını kur / kaldır": `~/.claude/settings.json`'a yalnız `lowmon-hook` girdilerini ekler / siler (`async`, anahtar sırası korunur, ilk yazmada `.lowmon-backup`, geçersiz JSON'a dokunmaz); `install.ps1` `lowmon-hook.exe`'yi kurar (ADR-0034 Parça 4)
- Claude Code etkinlik balonu: AI bloğunun üstünde yarı saydam konuşma balonu (`Thinking…`, araç adı, `Waiting for input`, `Done`); tam ekranda gizlenir; `taskbar.toml` `[ai] bubble`. Hook kurulumu Parça 4'te (ADR-0034 Parça 3)
- `lowmon-hook.exe` (Claude Code hook komutu) + tray alıcısı: hook olayı → `WM_COPYDATA` → etkinlik durumu; şimdilik yalnız `deck.log`'a yazılır, balon Parça 3'te (ADR-0034 Parça 2)
- `lowmon_ai::activity`: Claude Code hook olaylarından etkinlik durumu (çalışıyor / bekliyor / bitti), oturum önceliği, bayat kayıt; henüz hiçbir yere bağlı değil (ADR-0034 Parça 1)
- İngilizce arayüz: `ai.toml` `language = "en"` artık tray menüsünü, tooltip / bildirim / ileti kutularını ve `lowmon-ui`'ın tüm sekmelerini de İngilizce yapar (önceden yalnız taskbar metni); sayılar dile göre biçimlenir (ADR-0032 Dil kapsamı)
- Taskbar blokları monitör başına: sistem ızgarası varsayılan olarak ikinci monitörün taskbar'ında (yoksa AI'ın yanında); `taskbar.toml` `[sys] monitor` / `[ai] monitor` (`other` dahil). Monitör takılıp çıkarılınca bloklar yeniden kurulur (ADR-0033 Faz 3)
- Taskbar sistem ızgarası: `CPU / GPU / MEM / ↑` ve `CPU °C / GPU °C / HDD °C / ↓` (2 × 4), AI bloğunun sağında; eşik renkleri, sol tık `lowmon-ui`. `lowmon-taskbar` çok bloklu hücre ızgarası oldu; `taskbar.toml` `[sys]` / `[ai]` (ADR-0033 Faz 2)
- `lowmon-sensors` crate: GPU % + °C (D3DKMT, üretici DLL'i yok), disk °C, CPU °C (ACPI termal bölge); taskbar sistem ızgarası için, tray entegrasyonu Faz 2 (ADR-0033 Faz 1)
- `lowmon-ui` "AI" sekmesi: Claude limit çizgisi, token dökümü (araç grubu başına), oturum tablosu; Son oturum / Bugün / Bu hafta. Taskbar göstergesine sol tık ve "AI kullanımı ▸ Rapor" bu sekmeyi açar (`lowmon-ui --ai`). `ai.toml`: `report_sessions`, `summary_dir` (ADR-0032 Faz 5)
- Tray "AI kullanımı ▸": "Panodan sessionKey kaydet" (DPAPI, pano boşaltılır) / "sessionKey'i sil". `install.ps1` eski C++ ai-usage-bar'ı kapatır (süreç, `ClaudeUsageBar` autostart), limit CSV'lerini ve `session.bin`'i `%LOCALAPPDATA%\LowMonitor\ai`'ye taşır, eski klasörü siler (ADR-0032 Faz 4)
- AI kullanımı telefonda (LowDeck "AI" bölümü) ve `lowmon-ui` Canlı sekmesinde (bant): deck `TOPIC_AI` yayını, son durum önbellekli; `lowdeck-proto` rev `ec2ce3d` (ADR-0032 Faz 3)
- Tray: Claude kullanımı taskbar'da (`Oturum %33 · 4s16dk` / `Hafta %68 · …`, tempo rengi), "AI kullanımı ▸" menüsü, tooltip'te `AI %33/%68`. Yeni `lowmon-taskbar` crate: taskbar'a gömülü gösterge (alt pencere + GDI+, yoklama yok); ayar `%APPDATA%\LowMonitor\taskbar.toml` (ADR-0032 Faz 2)
- `lowmon-ai` crate: Claude abonelik kullanımı (oturum + hafta %, reset, tempo seviyesi), Claude Code OAuth / sessionKey, CSV geçmişi; ai-usage-bar'ın Rust portu, tray entegrasyonu Faz 2 (ADR-0032 Faz 1)
- `install.ps1`: "LowMonitor deck" firewall kuralı (TCP deck portu + UDP 47811) ve eski LowDeck PC izlerinin temizliği (agent/desktop süreçleri, `LowDeckAgent` autostart, `UiExe`, "LowDeck agent" kuralı) (ADR-0031 Faz 4)
- `lowmon-ui`: PC arayüzü (Canlı, Olaylar, Geçmiş, Süreçler) bu repoda; LowDeck masaüstünden taşındı, veri tray'deki deck'ten, ayar `deck.toml`. Tray "Arayüzü aç" yanındaki `lowmon-ui.exe`'yi açar, `install.ps1` onu da kurar (ADR-0031 Faz 3)
- `lowmon-tray` telefon sunucusunu (`lowmon-deck`) başlatır: "Telefon ▸" menüsü, tooltip'te bağlı telefon, `%APPDATA%\LowMonitor\deck.toml` (ilk açılışta LowDeck `agent.cfg`'den taşınır). Port kullanımdaysa tray çalışmaya devam eder (ADR-0031 Faz 2)
- `lowmon-deck` crate: LowDeck agent sunucusu kütüphane olarak (hub, dinleyiciler, UDP keşif, Core Audio/SMTC/kilit, pipe köprüsü); `start(cfg) -> Running`. Tray entegrasyonu Faz 2 (ADR-0031)
- `lowmon-net` (M6c): `/v1/info` (host, çekirdek, toplam RAM, disk modeli, arayüz adı); `lowmon-svc install` firewall kuralı ekler, `uninstall` siler (ADR-0025)
- `lowmon-net` (M6b): `lowmon-net pair` / `POST /v1/pair` eşleştirme, token (SHA-256 + DPAPI), Bearer / `?token=`, IP başına 1 s kısıt + 10 hata → 10 dk ban, Origin listesi, `unpair --all`, LAN IP'ye bind (ADR-0024)
- `lowmon-net` (M6a): `ws://127.0.0.1:47800/v1/live` 1 Hz JSON yayını, `rate_ms` 1000/2000/5000, ping/pong, en fazla 4 istemci; ayar `%APPDATA%\LowMonitor\net.toml` (ADR-0023)
- Lisans: MIT OR Apache-2.0
- `lowmon-proto` crate'i: metrik tipleri + pipe protokolü, yalnız serde + postcard (ADR-0022)
- Proje iskeleti, spesifikasyon, ADR-0001..0014, pre-push hook, tag tabanlı release workflow
- `lowmon-svc`: boş Windows servisi, `install | uninstall | start | stop` komutları
- `lowmon-svc`: `\\.\pipe\LowMonitor` sunucusu (Hello/Subscribe/Unsubscribe, canlı Sample/Top)
- `lowmon-tray`: CPU/RAM çubuk ikonu, tooltip, sağ tık menüsü, servis yoksa gri + 10 s'de yeniden bağlanma
- `lowmon-tray`: "Windows ile başlat" menü seçeneği ve `--autostart on|off` (HKCU Run)
- Pipe `Export` (admin) ve `lwm-dump --export`: servis loglarını CSV olarak dışa aktarma
- Pipe `QueryRange` (herkes): `Raw | Minute` çözünürlükte metrik geçmişi, tipli `Range` çerçeveleri (ADR-0020)
