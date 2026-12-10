/**
 * The news feeds: every published GitHub release of the Verdalis suite and of
 * the plugins in Ravetracer/audio-plugins, newest first, as Atom
 * (feed.atom) and RSS 2.0 (feed.rss). A plugin's first release is announced
 * as a new plugin, every later one as an update.
 *
 * The feeds are static files written at build time, so they show the
 * releases that existed when the site was last built. The GitHub answers are
 * kept in .cache/releases.json, which is used when GitHub cannot be reached
 * (set GITHUB_TOKEN to lift the anonymous rate limit of 60 requests per hour).
 */
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';

const REPOS = { suite: 'Ravetracer/Verdalis', plugins: 'Ravetracer/audio-plugins' };
const MAX_ENTRIES = 60;

const escXml = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&apos;' })[c]);
const escHtml = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);

async function fetchReleases(repo) {
  const headers = { Accept: 'application/vnd.github+json', 'User-Agent': 'verdalis-website-build' };
  if (process.env.GITHUB_TOKEN) headers.Authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  const all = [];
  for (let page = 1; page <= 10; page++) {
    const res = await fetch(`https://api.github.com/repos/${repo}/releases?per_page=100&page=${page}`, { headers });
    if (!res.ok) throw new Error(`${repo}: GitHub answered ${res.status}`);
    const batch = await res.json();
    all.push(...batch.map(r => ({
      tag: r.tag_name, name: r.name, url: r.html_url, body: r.body || '',
      published: r.published_at, draft: r.draft, prerelease: r.prerelease,
    })));
    if (batch.length < 100) break;
  }
  return all.filter(r => !r.draft && !r.prerelease && r.published);
}

// Inline Markdown: code, bold, italics, links. Everything else is escaped.
function inline(s) {
  return escHtml(s)
    .replace(/`([^`]+)`/g, '<code>$1</code>')
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|[^*])\*([^*\s][^*]*)\*/g, '$1<em>$2</em>')
    .replace(/\[([^\]]+)\]\((https?:[^)\s]+)\)/g, '<a href="$2">$1</a>');
}

// The news part of a release note (everything before its Download section)
// as simple HTML: headings, paragraphs and lists. Tables are left out.
function notesHtml(body) {
  const news = body.replace(/\r/g, '').split(/^#{1,4}\s+Download\b/m)[0];
  const out = [];
  let para = [], list = null;
  const flush = () => {
    if (para.length) out.push(`<p>${inline(para.join(' '))}</p>`);
    if (list) out.push(`<ul>${list.map(i => `<li>${inline(i)}</li>`).join('')}</ul>`);
    para = []; list = null;
  };
  for (const raw of news.split('\n')) {
    const line = raw.trim();
    if (!line || line.startsWith('|')) { flush(); continue; }
    const h = line.match(/^#{1,6}\s+(.*)$/);
    if (h) { flush(); out.push(`<h3>${inline(h[1])}</h3>`); continue; }
    const li = line.match(/^[-*]\s+(.*)$/);
    if (li) { if (para.length) { out.push(`<p>${inline(para.join(' '))}</p>`); para = []; } (list ||= []).push(li[1]); continue; }
    if (list) flush();
    para.push(line);
  }
  flush();
  return out.join('\n');
}

const plainText = html => html.replace(/<[^>]+>/g, ' ').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&amp;/g, '&').replace(/\s+/g, ' ').trim();

/** Turns the releases into feed entries: which plugin, new or updated. */
function entries(releases, content, siteUrl) {
  const prefixes = [];
  for (const p of content.plugins) {
    if (!p.release) continue;
    const slugs = new Set([p.release.tag, ...(p.aliases || []).map(a => `${a}-v`)]);
    for (const t of slugs) prefixes.push({ prefix: t, plugin: p });
  }
  const list = [];
  for (const r of releases.plugins) {
    const hit = prefixes.filter(x => r.tag.startsWith(x.prefix)).sort((a, b) => b.prefix.length - a.prefix.length)[0];
    if (!hit) continue;
    list.push({ r, plugin: hit.plugin, version: r.tag.slice(hit.prefix.length) });
  }
  for (const r of releases.suite) list.push({ r, plugin: null, version: r.tag.replace(/^v/, '') });

  // A plugin's (or the suite's) earliest release introduced it.
  const first = new Map();
  for (const e of list) {
    const key = e.plugin ? e.plugin.slug : 'suite';
    if (!first.has(key) || e.r.published < first.get(key).r.published) first.set(key, e);
  }
  return list.map(e => {
    const name = e.plugin ? e.plugin.name : 'The Verdalis suite';
    const isNew = first.get(e.plugin ? e.plugin.slug : 'suite') === e;
    const title = isNew ? `New: ${e.plugin ? e.plugin.name : 'Verdalis suite'} ${e.version}` : `${name} ${e.version}`;
    const page = e.plugin ? `${siteUrl}#/plugin/${e.plugin.slug}` : `${siteUrl}#/suite`;
    const intro = e.plugin ? `<p><em>${escHtml(e.plugin.tagline)}</em></p>\n` : '';
    const html = `${intro}${notesHtml(e.r.body)}\n<p><a href="${escHtml(page)}">${escHtml(e.plugin ? e.plugin.name : 'Verdalis')} on the website</a> · <a href="${escHtml(e.r.url)}">release notes and downloads on GitHub</a></p>`;
    return { id: e.r.url, title, link: page, release: e.r.url, published: e.r.published, html, category: e.plugin ? e.plugin.name : 'Verdalis' };
  }).sort((a, b) => b.published.localeCompare(a.published)).slice(0, MAX_ENTRIES);
}

function atom(list, { siteUrl, title, subtitle }) {
  const updated = list[0]?.published || new Date().toISOString();
  return `<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>${escXml(title)}</title>
  <subtitle>${escXml(subtitle)}</subtitle>
  <id>${escXml(siteUrl)}</id>
  <link rel="alternate" type="text/html" href="${escXml(siteUrl)}"/>
  <link rel="self" type="application/atom+xml" href="${escXml(siteUrl)}feed.atom"/>
  <updated>${updated}</updated>
  <author><name>Ravetracer</name></author>
  <icon>${escXml(siteUrl)}assets/img/apple-touch-icon.png</icon>
${list.map(e => `  <entry>
    <title>${escXml(e.title)}</title>
    <id>${escXml(e.id)}</id>
    <link rel="alternate" type="text/html" href="${escXml(e.link)}"/>
    <link rel="related" type="text/html" href="${escXml(e.release)}"/>
    <published>${e.published}</published>
    <updated>${e.published}</updated>
    <category term="${escXml(e.category)}"/>
    <summary>${escXml(plainText(e.html).slice(0, 280))}</summary>
    <content type="html">${escXml(e.html)}</content>
  </entry>`).join('\n')}
</feed>
`;
}

function rss(list, { siteUrl, title, subtitle }) {
  const date = iso => new Date(iso).toUTCString();
  return `<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom">
  <channel>
    <title>${escXml(title)}</title>
    <link>${escXml(siteUrl)}</link>
    <description>${escXml(subtitle)}</description>
    <language>en</language>
    <atom:link href="${escXml(siteUrl)}feed.rss" rel="self" type="application/rss+xml"/>
    <lastBuildDate>${date(list[0]?.published || new Date().toISOString())}</lastBuildDate>
${list.map(e => `    <item>
      <title>${escXml(e.title)}</title>
      <link>${escXml(e.link)}</link>
      <guid isPermaLink="true">${escXml(e.id)}</guid>
      <pubDate>${date(e.published)}</pubDate>
      <category>${escXml(e.category)}</category>
      <description>${escXml(e.html)}</description>
    </item>`).join('\n')}
  </channel>
</rss>
`;
}

/** Writes feed.atom and feed.rss into `out`; returns the number of entries. */
export async function buildFeeds({ content, siteUrl, out, cacheDir, warn }) {
  const cacheFile = path.join(cacheDir, 'releases.json');
  let releases;
  try {
    releases = { suite: await fetchReleases(REPOS.suite), plugins: await fetchReleases(REPOS.plugins) };
    await writeFile(cacheFile, JSON.stringify(releases));
  } catch (err) {
    try {
      releases = JSON.parse(await readFile(cacheFile, 'utf8'));
      warn(`feeds: ${err.message}; using the releases cached in .cache/releases.json`);
    } catch {
      warn(`feeds: ${err.message} and no cached releases; the feeds are not written`);
      return 0;
    }
  }
  const list = entries(releases, content, siteUrl);
  const meta = { siteUrl, title: 'Verdalis and Ravetracer plugins', subtitle: 'New free audio plugins and updates, from their GitHub releases.' };
  await writeFile(path.join(out, 'feed.atom'), atom(list, meta));
  await writeFile(path.join(out, 'feed.rss'), rss(list, meta));
  return list.length;
}
