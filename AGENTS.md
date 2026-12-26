# LowMonitor — ajan yönlendirmesi
Bu repoda çalışmaya başlamadan önce sırayla oku:
0. `CLAUDE-RULES.md` — ortak genel kurallar
1. `CLAUDE.md` — proje kuralları ve mimari (tek kaynak, burada tekrar etme)
2. `HANDOFF.md` — son durum, açık sorun, sıradaki adımlar, "Dokunma" listesi
3. `docs/spesifikasyon.md` — teknik tek doğruluk kaynağı
4. `docs/referans/repo-haritasi.md` — kodda ne nerede, bir değişiklik hangi dosyalara dokunur

Kurallar:
- Eksik bilgi varsa varsayma, sor.
- Oturum sonunda (veya bağlam dolmadan) `HANDOFF.md`'yi güncelle ve `docs/devlog/YYYY-MM-DD.md`'ye ekle.
- "Dokunma" listesindeki dosyaları değiştirme.
- main'e doğrudan push yok: dal → PR → squash merge (ADR-0021).
