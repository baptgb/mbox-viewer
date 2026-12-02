// Fills the download buttons with direct links to the latest release assets.
(function () {
  var mac = document.getElementById("dl-mac");
  var win = document.getElementById("dl-win");
  if (!mac || !win || !window.fetch) return;

  fetch("https://api.github.com/repos/baptgb/mbox-viewer/releases/latest", {
    headers: { Accept: "application/vnd.github+json" }
  })
    .then(function (r) { return r.ok ? r.json() : Promise.reject(r.status); })
    .then(function (rel) {
      (rel.assets || []).forEach(function (a) {
        if (/_universal\.dmg$/.test(a.name)) mac.href = a.browser_download_url;
        else if (/_x64-setup\.exe$/.test(a.name)) win.href = a.browser_download_url;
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
    .catch(function () { /* buttons keep pointing to the releases page */ });
})();
