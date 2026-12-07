// Caches the app shell only, so the installed app opens without the host.
// Everything under api/ goes straight to the network and is never stored.
const CACHE = 'gentle-shell-shell-v1';
const SHELL = ['./', 'app.js', 'app.css', 'manifest.webmanifest', 'icon.svg'];
const scope = new URL('./', self.location.href);
const shellUrls = new Set(SHELL.map((path) => new URL(path, scope).href));
const apiPath = new URL('api/', scope).pathname;

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(CACHE)
      .then((cache) => cache.addAll(SHELL.map((path) => new Request(new URL(path, scope), { cache: 'reload' }))))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((key) => key !== CACHE).map((key) => caches.delete(key))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener('fetch', (event) => {
  const request = event.request;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);
  if (url.origin !== scope.origin || url.pathname.startsWith(apiPath)) return;
  url.search = '';
  url.hash = '';
  const key = request.mode === 'navigate' ? scope.href : url.href;
  if (!shellUrls.has(key)) return;
  // Network first, so a new server version reaches the phone on the next
  // open; the cached copy only when the host can't be reached.
  event.respondWith(
    fetch(request)
      .then((response) => {
        if (response.ok) {
          const copy = response.clone();
          caches.open(CACHE).then((cache) => cache.put(key, copy));
        }
        return response;
      })
      .catch(() => caches.match(key).then((cached) => cached || Response.error())),
  );
});
