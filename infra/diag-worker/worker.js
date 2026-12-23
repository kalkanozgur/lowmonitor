// LowMonitor tanılama raporunu alır, gizli depoda issue açar (ADR-0076). Kurulum: README.md
const MAX = 60_000; // GitHub issue sınırı 65 536 karakter

const reply = (status) => new Response(null, { status });

export default {
  async fetch(req, env) {
    if (new URL(req.url).pathname !== "/report") return reply(404);
    if (req.method !== "POST") return reply(405);
    // shortcut: sınır yaklaşık ve IP başına; dağıtık spam gelirse günlük üst sınır (Durable Object) ekle
    const key = req.headers.get("cf-connecting-ip") ?? "";
    if (!(await env.LIMITER.limit({ key })).success) return reply(429);
    // Uzunluğu bildirilmeyen gövde okunmaz: 100 MB'a kadar gelebilir
    const size = Number(req.headers.get("content-length"));
    if (!(size > 0 && size <= MAX)) return reply(413);
    const text = await req.text();
    if (!text.includes("LowMonitor tanılama")) return reply(400);

    const version = /^LowMonitor\/(\d+\.\d+\.\d+)$/.exec(req.headers.get("user-agent") ?? "")?.[1] ?? "?";
    // Çit, metindeki en uzun ters tırnak dizisinden uzun: içerik dışarı taşıp @bahsetme ya da bağlantı olamaz
    const run = (text.match(/`+/g) ?? []).reduce((n, m) => Math.max(n, m.length), 2);
    const fence = "`".repeat(run + 1);
    const res = await fetch(`https://api.github.com/repos/${env.REPO}/issues`, {
      method: "POST",
      headers: {
        authorization: `Bearer ${env.GITHUB_TOKEN}`,
        accept: "application/vnd.github+json",
        "user-agent": "lowmonitor-diag",
      },
      body: JSON.stringify({
        title: `Tanılama raporu: LowMonitor v${version}`,
        body: `${fence}text\n${text}\n${fence}`,
      }),
    });
    if (res.status !== 201) console.error("GitHub", res.status);
    return reply(res.status === 201 ? 201 : 502);
  },
};
