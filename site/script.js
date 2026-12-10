// Ember landing page: theme, menu, tour, reveal on scroll, download links from the latest
// GitHub release, and the sparks behind the hero. Everything degrades to plain links without it.
(function () {
  "use strict";
  var root = document.documentElement;
  var REPO = "LucianoAdonis/ember";
  var reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  var darkQuery = window.matchMedia("(prefers-color-scheme: dark)");

  function isDark() {
    var t = root.dataset.theme;
    return t ? t === "dark" : darkQuery.matches;
  }

  // Screenshots: one light and one dark copy of each, picked by the effective theme.
  function syncShots() {
    var suffix = isDark() ? "dark" : "light";
    document.querySelectorAll("img[data-shot]").forEach(function (img) {
      var src = "screenshots/" + img.dataset.shot + "-" + suffix + ".webp";
      if (img.getAttribute("src") !== src) img.setAttribute("src", src);
    });
  }
  syncShots();
  if (darkQuery.addEventListener) darkQuery.addEventListener("change", syncShots);

  document.getElementById("theme-toggle").addEventListener("click", function () {
    var next = isDark() ? "light" : "dark";
    root.dataset.theme = next;
    try { localStorage.setItem("ember-site-theme", next); } catch (e) {}
    syncShots();
  });

  // Sticky nav background once scrolled.
  var nav = document.getElementById("nav");
  function onScroll() { nav.classList.toggle("scrolled", window.scrollY > 8); }
  onScroll();
  window.addEventListener("scroll", onScroll, { passive: true });

  // Mobile menu.
  var menuBtn = document.getElementById("menu-btn");
  var links = document.getElementById("nav-links");
  function setMenu(open) {
    links.classList.toggle("open", open);
    menuBtn.setAttribute("aria-expanded", String(open));
    menuBtn.setAttribute("aria-label", open ? "Close menu" : "Open menu");
  }
  menuBtn.addEventListener("click", function () { setMenu(!links.classList.contains("open")); });
  links.addEventListener("click", function (e) { if (e.target.closest("a")) setMenu(false); });
  document.addEventListener("keydown", function (e) { if (e.key === "Escape") setMenu(false); });

  // Reveal on scroll.
  var revealed = document.querySelectorAll(".reveal");
  if ("IntersectionObserver" in window && !reduceMotion) {
    var io = new IntersectionObserver(function (entries) {
      entries.forEach(function (en) { if (en.isIntersecting) { en.target.classList.add("in"); io.unobserve(en.target); } });
    }, { rootMargin: "0px 0px -8% 0px" });
    revealed.forEach(function (el) { io.observe(el); });
  } else {
    revealed.forEach(function (el) { el.classList.add("in"); });
  }

  // Tour: tabs with arrow keys, previous and next, autoplay that pauses on interaction.
  var tour = document.getElementById("tour-carousel");
  if (tour) {
    var tabs = Array.prototype.slice.call(tour.querySelectorAll('[role="tab"]'));
    var playBtn = document.getElementById("tour-play");
    var DWELL = 7000;
    var index = 0, timer = null, playing = !reduceMotion, visible = false;
    tour.style.setProperty("--tour-ms", DWELL + "ms");

    function show(i, focus) {
      index = (i + tabs.length) % tabs.length;
      tabs.forEach(function (t, k) {
        var on = k === index;
        t.setAttribute("aria-selected", String(on));
        t.tabIndex = on ? 0 : -1;
        var panel = document.getElementById(t.getAttribute("aria-controls"));
        panel.hidden = !on;
        if (on) { panel.classList.remove("enter"); void panel.offsetWidth; panel.classList.add("enter"); }
      });
      if (focus) tabs[index].focus();
      var tl = tabs[index];
      var bar = tl.parentElement;
      if (bar.scrollWidth > bar.clientWidth) bar.scrollTo({ left: tl.offsetLeft - 16, behavior: reduceMotion ? "auto" : "smooth" });
      schedule();
    }
    function schedule() {
      clearTimeout(timer);
      var run = playing && visible;
      tour.classList.toggle("playing", run);
      // Restart the progress bar animation.
      var b = tabs[index].querySelector(".tab-bar");
      b.style.animation = "none"; void b.offsetWidth; b.style.animation = "";
      if (run) timer = setTimeout(function () { show(index + 1); }, DWELL);
    }
    function setPlaying(p) {
      playing = p;
      playBtn.setAttribute("aria-pressed", String(!p));
      playBtn.setAttribute("aria-label", p ? "Pause the tour" : "Play the tour");
      schedule();
    }
    tabs.forEach(function (t, k) {
      t.addEventListener("click", function () { setPlaying(false); show(k); });
      t.addEventListener("keydown", function (e) {
        var d = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
        if (e.key === "Home") { e.preventDefault(); setPlaying(false); show(0, true); }
        else if (e.key === "End") { e.preventDefault(); setPlaying(false); show(tabs.length - 1, true); }
        else if (d) { e.preventDefault(); setPlaying(false); show(index + d, true); }
      });
    });
    tour.querySelectorAll("[data-step]").forEach(function (b) {
      b.addEventListener("click", function () { setPlaying(false); show(index + Number(b.dataset.step)); });
    });
    playBtn.addEventListener("click", function () { setPlaying(!playing); });
    if (reduceMotion) setPlaying(false);
    if ("IntersectionObserver" in window) {
      new IntersectionObserver(function (entries) {
        visible = entries[0].isIntersecting; schedule();
      }, { threshold: 0.35 }).observe(tour);
    }
  }

  // Downloads: link each button to the matching file of the latest release, and recommend
  // the visitor's system. Without the API (offline, rate limit) the buttons keep pointing at
  // the release page.
  var ASSETS = {
    "windows-setup": /_x64-setup\.exe$/,
    "windows-msi": /_x64_en-US\.msi$/,
    "mac-dmg": /_universal\.dmg$/,
    "linux-appimage": /_amd64\.AppImage$/,
    "linux-deb": /_amd64\.deb$/,
    "linux-rpm": /\.x86_64\.rpm$/
  };
  var ua = navigator.userAgent || "";
  var plat = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "";
  var mobile = /Android|iPhone|iPad|iPod/i.test(ua);
  var os = mobile ? null : /Win/i.test(plat + ua) ? "windows" : /Mac/i.test(plat + ua) ? "macos" : /Linux|X11/i.test(plat + ua) ? "linux" : null;
  var OS_LABEL = { windows: "Download for Windows", macos: "Download for Mac", linux: "Download for Linux" };
  var OS_ASSET = { windows: "windows-setup", macos: "mac-dmg", linux: "linux-appimage" };
  if (os) {
    document.getElementById("primary-label").textContent = OS_LABEL[os];
    var card = document.querySelector('.dl-card[data-os="' + os + '"]');
    if (card) card.classList.add("recommended");
  }

  function fmtDate(iso) {
    try { return new Date(iso).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" }); } catch (e) { return ""; }
  }
  if (window.fetch) {
    fetch("https://api.github.com/repos/" + REPO + "/releases/latest", { headers: { Accept: "application/vnd.github+json" } })
      .then(function (r) { if (!r.ok) throw new Error(String(r.status)); return r.json(); })
      .then(function (rel) {
        var found = {};
        (rel.assets || []).forEach(function (a) {
          Object.keys(ASSETS).forEach(function (k) { if (!found[k] && ASSETS[k].test(a.name)) found[k] = a; });
        });
        document.querySelectorAll("[data-asset]").forEach(function (el) {
          var a = found[el.dataset.asset];
          if (a) { el.href = a.browser_download_url; el.title = a.name + " (" + Math.round(a.size / 1048576) + " MB)"; }
        });
        if (os && found[OS_ASSET[os]]) document.getElementById("primary-download").href = found[OS_ASSET[os]].browser_download_url;
        var v = String(rel.tag_name || "").replace(/^v/, "");
        if (v) {
          var line = document.getElementById("release-line");
          line.textContent = "";
          line.appendChild(document.createTextNode("Version " + v + (rel.published_at ? ", released " + fmtDate(rel.published_at) : "") + ". "));
          var a = document.createElement("a");
          a.href = rel.html_url; a.textContent = "Release notes";
          line.appendChild(a);
          var note = document.getElementById("primary-note");
          note.textContent = "Version " + v + " for Windows, macOS (Apple Silicon and Intel) and Linux.";
        }
      })
      .catch(function () {});
  }

  // Sparks drifting up from the bottom of the hero.
  var canvas = document.getElementById("sparks");
  if (canvas && canvas.getContext && !reduceMotion) {
    var ctx = canvas.getContext("2d");
    var hero = canvas.parentElement;
    var w = 0, h = 0, dpr = 1, parts = [], running = true, raf = 0;
    function size() {
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      w = hero.clientWidth; h = hero.clientHeight;
      canvas.width = w * dpr; canvas.height = h * dpr;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      var n = Math.round(Math.min(46, w / 28));
      while (parts.length < n) parts.push(spawn(true));
      parts.length = n;
    }
    function spawn(anywhere) {
      return {
        x: Math.random() * w,
        y: anywhere ? Math.random() * h : h + 10,
        r: 0.6 + Math.random() * 1.8,
        vy: 0.25 + Math.random() * 0.6,
        sway: Math.random() * Math.PI * 2,
        life: 0.4 + Math.random() * 0.6
      };
    }
    function frame() {
      ctx.clearRect(0, 0, w, h);
      var dark = isDark();
      for (var i = 0; i < parts.length; i++) {
        var p = parts[i];
        p.y -= p.vy; p.sway += 0.012; p.x += Math.sin(p.sway) * 0.3;
        if (p.y < -10) parts[i] = p = spawn(false);
        var fade = Math.max(0, Math.min(1, p.y / h)) * p.life;
        ctx.beginPath();
        ctx.fillStyle = (dark ? "rgba(255,150,80," : "rgba(217,88,31,") + (fade * (dark ? 0.85 : 0.55)).toFixed(3) + ")";
        ctx.shadowColor = dark ? "rgba(255,120,50,0.9)" : "rgba(217,88,31,0.5)";
        ctx.shadowBlur = 8;
        ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2);
        ctx.fill();
      }
      if (running) raf = requestAnimationFrame(frame);
    }
    size();
    window.addEventListener("resize", size);
    if ("IntersectionObserver" in window) {
      new IntersectionObserver(function (entries) {
        var vis = entries[0].isIntersecting;
        if (vis && !running) { running = true; raf = requestAnimationFrame(frame); }
        if (!vis) { running = false; cancelAnimationFrame(raf); }
      }).observe(hero);
    }
    document.addEventListener("visibilitychange", function () {
      if (document.hidden) { running = false; cancelAnimationFrame(raf); }
      else if (!running) { running = true; raf = requestAnimationFrame(frame); }
    });
    raf = requestAnimationFrame(frame);
  }
})();
