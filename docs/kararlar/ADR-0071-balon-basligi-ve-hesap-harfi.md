# ADR-0071: Balon başlığında gerçek proje adı, köşede hesap harfi
- Tarih: 2026-12-22
- Durum: Kabul (kullanıcı, 2026-12-22: "daha mantıklı başlıklar yazsa", "session başlıkları da saçma olabiliyor", "bubble köşesinde w/p gibi işaretçiler olsa")
- İlgili: ADR-0051 (balon), ADR-0059 (hesap rozeti), ADR-0070 (iki balon)

## Bağlam
Başlık `cwd`'nin son parçasıydı: worktree'de rastgele ad (`reverent-hawking`), projesiz oturumda `scratch-…`. Çok hesaplı kullanımda balonun hangi hesaptan olduğu yalnız konumundan anlaşılıyordu.

## Karar
1. Claude masaüstü oturumunda başlık, oturum kaydındaki (`claude-code-sessions\*\*\<host>.json`) `originCwd`'nin proje klasörü (worktree yolu ayıklanır). Projesiz (`scratch-workspaces`) oturumda oturum başlığı (`title`). En çok 32 karakter. Kayıttan başka alan kullanılmaz.
2. Kayıt yalnız `host` taşıyan olaylarda (tur başı / sonu, bekleme) okunur; araç başına okunmaz. Bulunamazsa klasör adı kalır.
3. `lowmon-hook` worktree yolunda proje adını yollar (terminal oturumları için).
4. Birden çok Claude hesabı gösterilirken balonun sağ üst köşesinde bloktaki rozetle aynı harf durur. Tek hesapta ve Antigravity'de yok.

## Sonuçlar
- Kayıt biçimi belgelenmemiş; değişirse başlık klasör adına döner.
- Aynı projede iki oturum aynı başlığı gösterir.
- Oturum başlığı ekranda görünür (yalnız projesiz oturumda); ağa ve günlüğe yazılmaz.
