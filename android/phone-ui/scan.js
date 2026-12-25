// Scan a QR code into an address box (phone only): the camera full screen, read with jsQR (jsqr.js, Apache-2.0, as
// Arcade V1's own), loaded the first time. A payment link (dogecoin:D...?amount=1.5) gives the address and the amount.
(function () {
  let loading = null;
  const need = () => loading || (loading = new Promise((ok, no) => {
    if (window.jsQR) return ok();
    const s = document.createElement('script');
    s.src = 'jsqr.js'; s.onload = ok; s.onerror = () => { loading = null; no(new Error("the QR reader didn't load")); };
    document.head.appendChild(s);
  }));

  /** What a scanned text names: {to, amount?}. Payment links (coin:address?amount=), else the text as it is. */
  function read(text) {
    const t = String(text || '').trim();
    const m = t.match(/^([a-z][a-z0-9+.-]*):(?!\/\/)([^?]*)(?:\?(.*))?$/i);
    if (!m) return { to: t };
    const q = new URLSearchParams(m[3] || '');
    const amount = q.get('amount');
    return { to: decodeURIComponent(m[2]).trim(), amount: amount && /^[0-9]+(\.[0-9]+)?$/.test(amount) ? amount : null, coin: m[1].toLowerCase() };
  }
  window.scanRead = read;

  window.scanQr = async function (box, amountBox) {
    const field = document.getElementById(box);
    if (!field) return;
    const wrap = document.createElement('div');
    wrap.className = 'qrscan';
    wrap.innerHTML = '<video playsinline muted></video><div class="qrframe"></div><div class="qrsay">Point the camera at the QR code</div><button class="btn grey qrclose">Cancel</button>';
    document.body.appendChild(wrap);
    const video = wrap.querySelector('video'), say = wrap.querySelector('.qrsay');
    let stream = null, done = false;
    const stop = () => {
      done = true;
      if (stream) stream.getTracks().forEach((t) => t.stop());
      wrap.remove();
    };
    wrap.querySelector('.qrclose').onclick = stop;
    try {
      await need();
      stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: 'environment' } }, audio: false });
      if (done) return stop();
      video.srcObject = stream;
      await video.play();
    } catch (e) {
      say.textContent = /denied|NotAllowed/i.test(String(e && (e.name || e.message))) ? 'The camera is off for Arcade Browser: allow it in the phone\'s settings to scan.' : 'The camera didn\'t start: ' + (e && e.message || e);
      return;
    }
    const cv = document.createElement('canvas'), g = cv.getContext('2d', { willReadFrequently: true });
    const tick = () => {
      if (done) return;
      if (video.readyState >= 2 && video.videoWidth) {
        // (A smaller copy is read faster, and is plenty for a QR code.)
        const k = Math.min(1, 640 / Math.max(video.videoWidth, video.videoHeight));
        cv.width = Math.round(video.videoWidth * k); cv.height = Math.round(video.videoHeight * k);
        g.drawImage(video, 0, 0, cv.width, cv.height);
        const img = g.getImageData(0, 0, cv.width, cv.height);
        const hit = window.jsQR(img.data, img.width, img.height, { inversionAttempts: 'attemptBoth' });
        if (hit && hit.data) {
          const r = read(hit.data);
          stop();
          field.value = r.to;
          field.dispatchEvent(new Event('input', { bubbles: true }));
          const amt = amountBox && document.getElementById(amountBox);
          if (r.amount && amt && !amt.value.trim()) amt.value = r.amount;
          // (Leaving the box looks the name up and puts the address in, as when it's typed.)
          field.focus(); field.blur();
          if (window.toast) window.toast('Scanned: check the address before you send', 4000);
          return;
        }
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  };
})();
