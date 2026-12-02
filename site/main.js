// Fills the download buttons with direct links to the files of the latest release and shows its
// version. Without JavaScript, or when the GitHub API does not answer, the buttons keep pointing
// to the releases page and the version written at build time stays.
(function () {
  var links = {
    "dl-mac": /_universal\.dmg$/,
    "dl-win": /_x64-setup\.exe$/,
    "dl-linux": /_amd64\.AppImage$/,
    "dl-deb": /_amd64\.deb$/
  };
  if (!window.fetch || !document.getElementById("dl-mac")) return;

  fetch("https://api.github.com/repos/baptgb/mbox-viewer/releases/latest", {
    headers: { Accept: "application/vnd.github+json" }
  })
    .then(function (r) { return r.ok ? r.json() : Promise.reject(r.status); })
    .then(function (rel) {
      (rel.assets || []).forEach(function (a) {
        for (var id in links) {
          if (!links[id].test(a.name)) continue;
          var el = document.getElementById(id);
          if (el) el.href = a.browser_download_url;
        }
      });
      var v = String(rel.tag_name || "").replace(/^v/, "");
      if (!/^\d+(\.\d+)*/.test(v)) return;
      var spots = document.querySelectorAll("[data-version]");
      for (var i = 0; i < spots.length; i++) spots[i].textContent = v;
      var ld = document.getElementById("ld-app");
      if (ld) {
        try {
          var data = JSON.parse(ld.textContent);
          data.softwareVersion = v;
          ld.textContent = JSON.stringify(data);
        } catch (e) { /* keep the static data */ }
      }
    })
    .catch(function () { /* the buttons keep pointing to the releases page */ });
})();
