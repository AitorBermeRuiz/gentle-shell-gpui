// Caches the app shell only, so the installed app opens without the host.
// Everything under api/ goes straight to the network and is never stored.
const CACHE = 'gentle-shell-shell-v2';
const SHELL = ['./', 'app.js', 'dom.js', 'rich.js', 'surfaces.js', 'app.css', 'manifest.webmanifest', 'icon.svg', 'icon-192.png', 'badge.png'];
const scope = new URL('./', self.location.href);
const shellUrls = new Set(SHELL.map((path) => new URL(path, scope).href));
const apiPath = new URL('api/', scope).pathname;
// How long the network gets before a cached shell file answers instead.
const NETWORK_TIMEOUT = 4000;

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
  // Only the shell files themselves; any other page goes to the network.
  const key = url.href;
  if (!shellUrls.has(key)) return;
  event.respondWith(networkFirst(request, key));
});

// Network first, so a new server version reaches the phone on the next open;
// the cached copy when the host can't be reached or takes too long.
function networkFirst(request, key) {
  return new Promise((resolve) => {
    let settled = false;
    const answer = (response) => {
      if (settled || !response) return;
      settled = true;
      clearTimeout(timer);
      resolve(response);
    };
    const timer = setTimeout(() => caches.match(key).then(answer), NETWORK_TIMEOUT);
    fetch(request)
      .then((response) => {
        if (response.ok) {
          const copy = response.clone();
          caches.open(CACHE).then((cache) => cache.put(key, copy));
        }
        answer(response);
      })
      .catch(() => caches.match(key).then((cached) => answer(cached || Response.error())));
  });
}
