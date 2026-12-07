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

// Plays the terminal of the command line section once, when it scrolls into view. Without
// JavaScript, without IntersectionObserver or with reduced motion, the lines show at once.
(function () {
  var term = document.querySelector(".term");
  if (!term || !("IntersectionObserver" in window)) return;
  if (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  term.classList.add("is-armed");
  var io = new IntersectionObserver(function (entries) {
    for (var i = 0; i < entries.length; i++) {
      if (!entries[i].isIntersecting) continue;
      term.classList.add("is-playing");
      io.disconnect();
      return;
    }
  }, { rootMargin: "0px 0px -20% 0px" });
  io.observe(term);
})();

// Printing: open every closed <details> (the FAQ answers) so the printed page is complete, and
// close them again afterwards.
(function () {
  window.addEventListener("beforeprint", function () {
    var all = document.querySelectorAll("details:not([open])");
    for (var i = 0; i < all.length; i++) {
      all[i].setAttribute("open", "");
      all[i].setAttribute("data-print-opened", "");
    }
  });
  window.addEventListener("afterprint", function () {
    var all = document.querySelectorAll("details[data-print-opened]");
    for (var i = 0; i < all.length; i++) {
      all[i].removeAttribute("open");
      all[i].removeAttribute("data-print-opened");
    }
  });
})();
