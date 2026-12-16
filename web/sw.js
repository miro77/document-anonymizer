// Keeps the app working offline. build-web.sh stamps the version and the
// file list; a new build installs a new cache and deletes the old one.
// The model is cached by worker.js, in its own cache.

const VERSION = "__VERSION__";
const SHELL = `shell-${VERSION}`;
const FILES = __FILES__;

self.addEventListener("install", (e) => {
  // cache: "reload" skips the browser's HTTP cache: hosts like GitHub Pages
  // let it keep files for minutes, and a new version must not be cached from
  // a mix of old and new files.
  const requests = FILES.map((url) => new Request(url, { cache: "reload" }));
  e.waitUntil(caches.open(SHELL).then((c) => c.addAll(requests)).then(() => self.skipWaiting()));
});

self.addEventListener("activate", (e) => {
  e.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k.startsWith("shell-") && k !== SHELL).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (e) => {
  if (e.request.method !== "GET") return;
  e.respondWith(caches.match(e.request, { ignoreSearch: true }).then((hit) => hit ?? fetch(e.request)));
});
