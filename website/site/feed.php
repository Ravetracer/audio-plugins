<?php
/**
 * News feed of the Verdalis website: every published GitHub release of the
 * Verdalis suite and of the plugins in Ravetracer/audio-plugins, newest
 * first, as Atom (/feed.atom) or RSS 2.0 (/feed.rss). .htaccess maps both
 * addresses here.
 *
 * Security model:
 * - The only request input read is `format`, compared against a fixed list.
 *   Nothing else from the request reaches a URL, a path or the output.
 * - The server only ever contacts two fixed GitHub API addresses, over
 *   HTTPS with certificate verification, no redirects, a timeout and a size
 *   limit. At most one refresh runs at a time (file lock), at most every
 *   30 minutes (5 after a failure), so visitors cannot make it hammer GitHub.
 * - Every field taken from GitHub is type- and pattern-checked before it is
 *   cached; release notes are escaped first and then given a few fixed
 *   Markdown forms, links only to https addresses.
 * - The cache and the plugin list live in feed-data/, which .htaccess
 *   denies to the web.
 * - Errors are logged, never shown.
 *
 * Needs PHP 8.0+ with json and either curl or allow_url_fopen. Optional:
 * a GITHUB_TOKEN environment variable (read-only, public repos) lifts
 * GitHub's limit of 60 anonymous requests per hour, which a shared host's
 * IP address may share with other customers.
 */

declare(strict_types=1);

ini_set('display_errors', '0');
ini_set('log_errors', '1');
error_reporting(E_ALL);

// Every release is made in 'plugins'; the suite's are tagged SUITE_TAG<version>.
// 'suite' is the former Verdalis repository, where the suite's releases up to
// 0.32.0 were first published. Those were published again in 'plugins', and
// are read from 'suite' only for their original dates and entry ids, so that
// feed readers do not see them as new; their links go to 'plugins'.
const REPOS = ['suite' => 'Ravetracer/Verdalis', 'plugins' => 'Ravetracer/audio-plugins'];
const SUITE_TAG = 'verdalis-v';
const DATA_DIR = __DIR__ . '/feed-data';
const FRESH_SECONDS = 1800;
const RETRY_SECONDS = 300;
const MAX_RESPONSE_BYTES = 4 * 1024 * 1024;
const MAX_BODY_CHARS = 20000;
const MAX_ENTRIES = 60;
const FEED_TITLE = 'Verdalis and Ravetracer plugins';
const FEED_SUBTITLE = 'New free audio plugins and updates, from their GitHub releases.';

set_exception_handler(static function (Throwable $e): void {
    error_log('feed.php: ' . $e->getMessage());
    fail(503, 'The feed is not available right now.');
});

function fail(int $status, string $message, array $headers = []): void
{
    if (!headers_sent()) {
        http_response_code($status);
        header('Content-Type: text/plain; charset=utf-8');
        header('X-Content-Type-Options: nosniff');
        header('Cache-Control: no-store');
        foreach ($headers as $h) {
            header($h);
        }
    }
    echo $message, "\n";
    exit;
}

// ------------------------------------------------------------------ request

$method = $_SERVER['REQUEST_METHOD'] ?? 'GET';
if ($method !== 'GET' && $method !== 'HEAD') {
    fail(405, 'Method not allowed.', ['Allow: GET, HEAD']);
}
$format = $_GET['format'] ?? 'atom';
if (!is_string($format) || !in_array($format, ['atom', 'rss'], true)) {
    fail(404, 'Not found.');
}

// ------------------------------------------------------------------ helpers

/** Valid UTF-8 with only the characters XML 1.0 allows. */
function clean(string $s): string
{
    if (!preg_match('//u', $s)) {
        $s = htmlspecialchars_decode(htmlspecialchars($s, ENT_NOQUOTES | ENT_SUBSTITUTE, 'UTF-8'), ENT_NOQUOTES);
    }
    return (string) preg_replace('/[^\x{9}\x{A}\x{D}\x{20}-\x{D7FF}\x{E000}-\x{FFFD}\x{10000}-\x{10FFFF}]/u', '', $s);
}

/** The first $max characters (not bytes) of a string. */
function cut(string $s, int $max): string
{
    if (function_exists('mb_substr')) {
        return mb_substr($s, 0, $max, 'UTF-8');
    }
    return preg_match('/^.{0,' . $max . '}/us', $s, $m) ? $m[0] : clean(substr($s, 0, $max));
}

function x(string $s): string
{
    return htmlspecialchars(clean($s), ENT_QUOTES | ENT_XML1 | ENT_SUBSTITUTE, 'UTF-8');
}

function h(string $s): string
{
    return htmlspecialchars(clean($s), ENT_QUOTES | ENT_HTML5 | ENT_SUBSTITUTE, 'UTF-8');
}

function readJson(string $file): ?array
{
    if (!is_file($file)) {
        return null;
    }
    $raw = file_get_contents($file);
    if ($raw === false) {
        return null;
    }
    $data = json_decode($raw, true, 32);
    return is_array($data) ? $data : null;
}

/** Writes a file atomically: a temporary file in the same folder, then a rename. */
function writeJson(string $file, array $data): void
{
    $tmp = $file . '.' . bin2hex(random_bytes(6)) . '.tmp';
    $json = json_encode($data, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
    if (file_put_contents($tmp, $json, LOCK_EX) === false) {
        throw new RuntimeException('cannot write the feed cache');
    }
    @chmod($tmp, 0600);
    if (!rename($tmp, $file)) {
        @unlink($tmp);
        throw new RuntimeException('cannot replace the feed cache');
    }
}

// ------------------------------------------------------------------ GitHub

function httpGet(string $url): string
{
    $headers = [
        'Accept: application/vnd.github+json',
        'X-GitHub-Api-Version: 2022-11-28',
        'User-Agent: verdalis-website-feed',
    ];
    $token = getenv('GITHUB_TOKEN');
    if (is_string($token) && preg_match('/^[A-Za-z0-9_]{20,255}$/', $token)) {
        $headers[] = 'Authorization: Bearer ' . $token;
    }

    if (function_exists('curl_init')) {
        $body = '';
        $ch = curl_init($url);
        curl_setopt_array($ch, [
            CURLOPT_HTTPHEADER => $headers,
            CURLOPT_FOLLOWLOCATION => false,
            CURLOPT_PROTOCOLS => CURLPROTO_HTTPS,
            CURLOPT_SSL_VERIFYPEER => true,
            CURLOPT_SSL_VERIFYHOST => 2,
            CURLOPT_CONNECTTIMEOUT => 5,
            CURLOPT_TIMEOUT => 10,
            CURLOPT_WRITEFUNCTION => static function ($ch, string $chunk) use (&$body): int {
                if (strlen($body) + strlen($chunk) > MAX_RESPONSE_BYTES) {
                    return 0; // aborts the transfer
                }
                $body .= $chunk;
                return strlen($chunk);
            },
        ]);
        $ok = curl_exec($ch);
        $status = (int) curl_getinfo($ch, CURLINFO_RESPONSE_CODE);
        $error = curl_error($ch);
        curl_close($ch);
        if ($ok === false || $status !== 200) {
            throw new RuntimeException("GitHub request failed ($status) $error");
        }
        return $body;
    }

    if (!filter_var(ini_get('allow_url_fopen'), FILTER_VALIDATE_BOOLEAN)) {
        throw new RuntimeException('neither curl nor allow_url_fopen is available');
    }
    $context = stream_context_create([
        'http' => ['method' => 'GET', 'header' => implode("\r\n", $headers), 'timeout' => 10,
                   'follow_location' => 0, 'ignore_errors' => true],
        'ssl' => ['verify_peer' => true, 'verify_peer_name' => true],
    ]);
    $body = @file_get_contents($url, false, $context, 0, MAX_RESPONSE_BYTES + 1);
    $statusLine = $http_response_header[0] ?? '';
    if ($body === false || strlen($body) > MAX_RESPONSE_BYTES || !preg_match('#^HTTP/\S+ 200\b#', $statusLine)) {
        throw new RuntimeException("GitHub request failed ($statusLine)");
    }
    return $body;
}

/** The published releases of one repository, every field checked. */
function fetchReleases(string $repo): array
{
    $out = [];
    for ($page = 1; $page <= 3; $page++) {
        $batch = json_decode(httpGet("https://api.github.com/repos/$repo/releases?per_page=100&page=$page"), true, 16);
        if (!is_array($batch)) {
            throw new RuntimeException("$repo: unexpected answer");
        }
        foreach ($batch as $r) {
            if (!is_array($r) || ($r['draft'] ?? true) !== false || ($r['prerelease'] ?? true) !== false) {
                continue;
            }
            $tag = $r['tag_name'] ?? null;
            $url = $r['html_url'] ?? null;
            $published = $r['published_at'] ?? null;
            $body = $r['body'] ?? '';
            if (!is_string($tag) || !preg_match('/^[A-Za-z0-9._-]{1,64}$/', $tag)
                || !is_string($url) || $url !== "https://github.com/$repo/releases/tag/" . rawurlencode($tag)
                || !is_string($published) || !preg_match('/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/', $published)) {
                continue;
            }
            $out[] = [
                'tag' => $tag,
                'url' => $url,
                'published' => $published,
                'body' => cut(clean(is_string($body) ? $body : ''), MAX_BODY_CHARS),
            ];
        }
        if (count($batch) < 100) {
            break;
        }
    }
    return $out;
}

/** Cached releases; refreshed by one request at a time when stale. */
function releases(): ?array
{
    $cacheFile = DATA_DIR . '/releases.json';
    $cache = readJson($cacheFile);
    $valid = is_array($cache) && is_array($cache['suite'] ?? null) && is_array($cache['plugins'] ?? null)
        && empty($cache['empty']);
    // Also after a failed first fetch ('empty'): wait before asking again.
    $checked = is_array($cache) ? (int) ($cache['checked'] ?? 0) : 0;
    $wait = $valid && ($cache['ok'] ?? false) ? FRESH_SECONDS : RETRY_SECONDS;
    if (time() - $checked < $wait) {
        return $valid ? $cache : null;
    }

    $lock = @fopen(DATA_DIR . '/refresh.lock', 'c');
    if ($lock === false) {
        error_log('feed.php: cannot open feed-data/refresh.lock; is feed-data/ writable?');
        return $valid ? $cache : null;
    }
    if (!flock($lock, LOCK_EX | LOCK_NB)) {
        fclose($lock);
        return $valid ? $cache : null; // another request is refreshing
    }
    try {
        try {
            $fresh = ['suite' => fetchReleases(REPOS['suite']), 'plugins' => fetchReleases(REPOS['plugins'])];
            $cache = $fresh + ['checked' => time(), 'ok' => true];
        } catch (Throwable $e) {
            error_log('feed.php: ' . $e->getMessage());
            if (!$valid) {
                $cache = ['suite' => [], 'plugins' => [], 'checked' => time(), 'ok' => false, 'empty' => true];
            } else {
                $cache['checked'] = time();
                $cache['ok'] = false;
            }
        }
        writeJson($cacheFile, $cache);
    } finally {
        flock($lock, LOCK_UN);
        fclose($lock);
    }
    return empty($cache['empty']) ? $cache : null;
}

// ------------------------------------------------------------------ content

/** Inline Markdown on already escaped text: code, bold, italics, https links. */
function inline(string $s): string
{
    $s = h($s);
    $s = (string) preg_replace('/`([^`]+)`/', '<code>$1</code>', $s);
    $s = (string) preg_replace('/\*\*([^*]+)\*\*/', '<strong>$1</strong>', $s);
    $s = (string) preg_replace('/(^|[^*])\*([^*\s][^*]*)\*/', '$1<em>$2</em>', $s);
    return (string) preg_replace('/\[([^\]]+)\]\((https:\/\/[^)\s]+)\)/', '<a href="$2">$1</a>', $s);
}

/** The news part of a release note (before its Download section) as simple HTML. */
function notesHtml(string $body): string
{
    $news = preg_split('/^#{1,4}\s+Download\b/m', str_replace("\r", '', $body))[0] ?? '';
    $out = [];
    $para = [];
    $list = null;
    $flush = static function () use (&$out, &$para, &$list): void {
        if ($para) {
            $out[] = '<p>' . inline(implode(' ', $para)) . '</p>';
        }
        if ($list !== null) {
            $out[] = '<ul>' . implode('', array_map(static fn ($i) => '<li>' . inline($i) . '</li>', $list)) . '</ul>';
        }
        $para = [];
        $list = null;
    };
    foreach (explode("\n", $news) as $raw) {
        $line = trim($raw);
        if ($line === '' || $line[0] === '|') {
            $flush();
            continue;
        }
        if (preg_match('/^#{1,6}\s+(.*)$/', $line, $m)) {
            $flush();
            $out[] = '<h3>' . inline($m[1]) . '</h3>';
            continue;
        }
        if (preg_match('/^[-*]\s+(.*)$/', $line, $m)) {
            if ($para) {
                $out[] = '<p>' . inline(implode(' ', $para)) . '</p>';
                $para = [];
            }
            $list[] = $m[1];
            continue;
        }
        if ($list !== null) {
            $flush();
        }
        $para[] = $line;
    }
    $flush();
    return implode("\n", $out);
}

function loadConfig(): array
{
    $c = readJson(DATA_DIR . '/plugins.json');
    if (!is_array($c) || !is_string($c['siteUrl'] ?? null) || !preg_match('#^https://[a-z0-9.-]+/$#', $c['siteUrl'])
        || !is_array($c['plugins'] ?? null)) {
        throw new RuntimeException('feed-data/plugins.json is missing or invalid');
    }
    $plugins = [];
    foreach ($c['plugins'] as $p) {
        if (!is_array($p) || !is_string($p['slug'] ?? null) || !preg_match('/^[a-z0-9-]{1,40}$/', $p['slug'])
            || !is_string($p['name'] ?? null) || !is_string($p['tagline'] ?? null) || !is_array($p['prefixes'] ?? null)) {
            continue;
        }
        $prefixes = array_values(array_filter($p['prefixes'], static fn ($t) => is_string($t) && preg_match('/^[a-z0-9-]{1,40}-v$/', $t)));
        $plugins[] = ['slug' => $p['slug'], 'name' => $p['name'], 'tagline' => $p['tagline'], 'prefixes' => $prefixes];
    }
    return ['siteUrl' => $c['siteUrl'], 'plugins' => $plugins];
}

/** The feed entries: which plugin, new or update, newest first. */
function entries(array $releases, array $config): array
{
    $site = $config['siteUrl'];
    $list = [];
    $suite = []; // suite version => its release in 'plugins'
    foreach ($releases['plugins'] as $r) {
        if (str_starts_with($r['tag'], SUITE_TAG)) {
            $suite[substr($r['tag'], strlen(SUITE_TAG))] = $r;
        }
    }
    foreach ($releases['plugins'] as $r) {
        $best = null;
        foreach ($config['plugins'] as $p) {
            foreach ($p['prefixes'] as $prefix) {
                if (str_starts_with($r['tag'], $prefix) && ($best === null || strlen($prefix) > strlen($best[1]))) {
                    $best = [$p, $prefix];
                }
            }
        }
        if ($best !== null) {
            $list[] = ['r' => $r, 'p' => $best[0], 'version' => substr($r['tag'], strlen($best[1]))];
        }
    }
    foreach ($releases['suite'] as $r) {
        $version = (string) preg_replace('/^v/', '', $r['tag']);
        if (isset($suite[$version])) {
            // Published again in 'plugins': keep this one's date and id, link there
            $r['link'] = $suite[$version]['url'];
            unset($suite[$version]);
        }
        $list[] = ['r' => $r, 'p' => null, 'version' => $version];
    }
    foreach ($suite as $version => $r) {
        $list[] = ['r' => $r, 'p' => null, 'version' => (string) $version];
    }

    $first = [];
    foreach ($list as $i => $e) {
        $key = $e['p']['slug'] ?? '';
        if (!isset($first[$key]) || strcmp($e['r']['published'], $list[$first[$key]]['r']['published']) < 0) {
            $first[$key] = $i;
        }
    }

    $out = [];
    foreach ($list as $i => $e) {
        $p = $e['p'];
        $isNew = $first[$p['slug'] ?? ''] === $i;
        $name = $p ? $p['name'] : 'Verdalis suite';
        $title = ($isNew ? 'New: ' . $name : ($p ? $name : 'The Verdalis suite')) . ' ' . $e['version'];
        $page = $p ? $site . '#/plugin/' . $p['slug'] : $site . '#/suite';
        $html = ($p ? '<p><em>' . h($p['tagline']) . "</em></p>\n" : '')
            . notesHtml($e['r']['body'])
            . "\n<p><a href=\"" . h($page) . '">' . h($p ? $p['name'] : 'Verdalis') . ' on the website</a> · <a href="'
            . h($e['r']['link'] ?? $e['r']['url']) . '">release notes and downloads on GitHub</a></p>';
        $out[] = ['id' => $e['r']['url'], 'title' => $title, 'link' => $page, 'release' => $e['r']['link'] ?? $e['r']['url'],
                  'published' => $e['r']['published'], 'html' => $html, 'category' => $p ? $p['name'] : 'Verdalis'];
    }
    usort($out, static fn ($a, $b) => strcmp($b['published'], $a['published']));
    return array_slice($out, 0, MAX_ENTRIES);
}

function plainText(string $html, int $max): string
{
    $t = trim((string) preg_replace('/\s+/u', ' ', html_entity_decode(strip_tags((string) preg_replace('#</(p|h3|li)>#', ' ', $html)), ENT_QUOTES | ENT_HTML5, 'UTF-8')));
    $short = cut($t, $max - 1);
    return $short === $t ? $t : $short . '…';
}

function atom(array $list, string $site): string
{
    $updated = $list[0]['published'] ?? gmdate('Y-m-d\TH:i:s\Z');
    $o = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<feed xmlns=\"http://www.w3.org/2005/Atom\">\n"
        . '  <title>' . x(FEED_TITLE) . "</title>\n  <subtitle>" . x(FEED_SUBTITLE) . "</subtitle>\n"
        . '  <id>' . x($site) . "</id>\n"
        . '  <link rel="alternate" type="text/html" href="' . x($site) . "\"/>\n"
        . '  <link rel="self" type="application/atom+xml" href="' . x($site . 'feed.atom') . "\"/>\n"
        . "  <updated>$updated</updated>\n  <author><name>Ravetracer</name></author>\n"
        . '  <icon>' . x($site . 'assets/img/apple-touch-icon.png') . "</icon>\n";
    foreach ($list as $e) {
        $o .= "  <entry>\n    <title>" . x($e['title']) . "</title>\n    <id>" . x($e['id']) . "</id>\n"
            . '    <link rel="alternate" type="text/html" href="' . x($e['link']) . "\"/>\n"
            . '    <link rel="related" type="text/html" href="' . x($e['release']) . "\"/>\n"
            . "    <published>{$e['published']}</published>\n    <updated>{$e['published']}</updated>\n"
            . '    <category term="' . x($e['category']) . "\"/>\n"
            . '    <summary>' . x(plainText($e['html'], 280)) . "</summary>\n"
            . '    <content type="html">' . x($e['html']) . "</content>\n  </entry>\n";
    }
    return $o . "</feed>\n";
}

function rss(array $list, string $site): string
{
    $date = static fn (string $iso): string => (new DateTimeImmutable($iso))->format(DATE_RSS);
    $o = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n  <channel>\n"
        . '    <title>' . x(FEED_TITLE) . "</title>\n    <link>" . x($site) . "</link>\n"
        . '    <description>' . x(FEED_SUBTITLE) . "</description>\n    <language>en</language>\n"
        . '    <atom:link href="' . x($site . 'feed.rss') . "\" rel=\"self\" type=\"application/rss+xml\"/>\n"
        . '    <lastBuildDate>' . $date($list[0]['published'] ?? gmdate('Y-m-d\TH:i:s\Z')) . "</lastBuildDate>\n";
    foreach ($list as $e) {
        $o .= "    <item>\n      <title>" . x($e['title']) . "</title>\n      <link>" . x($e['link']) . "</link>\n"
            . '      <guid isPermaLink="true">' . x($e['id']) . "</guid>\n"
            . '      <pubDate>' . $date($e['published']) . "</pubDate>\n"
            . '      <category>' . x($e['category']) . "</category>\n"
            . '      <description>' . x($e['html']) . "</description>\n    </item>\n";
    }
    return $o . "  </channel>\n</rss>\n";
}

/**
 * When this format's feed body last changed, as a Unix time; null if it
 * cannot be kept. Taken from feed-data/state-<format>.json, which holds the
 * ETag of the last body served: a different ETag means new content, so the
 * time moves on. Release dates are not used, because an edited note or a
 * release published with an earlier date changes the feed without making
 * its newest entry newer, and readers asking with If-Modified-Since would
 * then never see the change.
 */
function lastModified(string $format, string $etag): ?int
{
    $file = DATA_DIR . "/state-$format.json";
    $state = readJson($file);
    $modified = is_array($state) ? (int) ($state['modified'] ?? 0) : 0;
    if (is_array($state) && ($state['etag'] ?? null) === $etag && $modified > 0) {
        return $modified;
    }
    $modified = max(time(), $modified + 1);
    try {
        writeJson($file, ['etag' => $etag, 'modified' => $modified]);
    } catch (Throwable $e) {
        error_log('feed.php: ' . $e->getMessage());
        return null;
    }
    return $modified;
}

// ------------------------------------------------------------------ response

$config = loadConfig();
$releases = releases();
if ($releases === null) {
    fail(503, 'The feed is not available right now; please try again later.', ['Retry-After: 300']);
}
$list = entries($releases, $config);
$body = $format === 'rss' ? rss($list, $config['siteUrl']) : atom($list, $config['siteUrl']);
$etag = '"' . sha1($body) . '"';

header('Content-Type: ' . ($format === 'rss' ? 'application/rss+xml' : 'application/atom+xml') . '; charset=utf-8');
header('X-Content-Type-Options: nosniff');
header("Content-Security-Policy: default-src 'none'; sandbox");
header('Cache-Control: public, max-age=900');
header('ETag: ' . $etag);
$modified = lastModified($format, $etag);
if ($modified !== null) {
    header('Last-Modified: ' . gmdate('D, d M Y H:i:s', $modified) . ' GMT');
}
// If-None-Match decides when sent; If-Modified-Since only without it (RFC 9110, 13.2.2).
$ifNoneMatch = $_SERVER['HTTP_IF_NONE_MATCH'] ?? null;
$ifModifiedSince = $_SERVER['HTTP_IF_MODIFIED_SINCE'] ?? null;
if (is_string($ifNoneMatch)) {
    $notModified = in_array($etag, array_map('trim', explode(',', $ifNoneMatch)), true);
} else {
    $since = is_string($ifModifiedSince) ? strtotime($ifModifiedSince) : false;
    $notModified = $modified !== null && $since !== false && $since >= $modified;
}
if ($notModified) {
    http_response_code(304);
    exit;
}
if ($method === 'HEAD') {
    exit;
}
echo $body;
