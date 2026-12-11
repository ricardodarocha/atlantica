(() => {
  const $ = (id) => document.getElementById(id);
  const drop = $('drop'), input = $('file'), preview = $('preview');
  const form = $('form'), enviar = $('enviar'), progresso = $('progresso'), resultado = $('resultado');
  let arquivo = null;

  function escolher(f) {
    if (!f) return;
    if (!/^image\/(jpeg|png|gif|webp)$/.test(f.type)) {
      mostrar(false, 'Formato não suportado. Use JPEG, PNG, GIF ou WebP.');
      return;
    }
    arquivo = f;
    if (preview.src) URL.revokeObjectURL(preview.src);
    preview.src = URL.createObjectURL(f);
    drop.classList.add('tem-foto');
    resultado.classList.add('oculto');
  }

  drop.addEventListener('click', () => input.click());
  drop.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); input.click(); }
  });
  input.addEventListener('change', () => escolher(input.files[0]));

  ['dragenter', 'dragover'].forEach((ev) =>
    drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.add('sobre'); }));
  ['dragleave', 'drop'].forEach((ev) =>
    drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.remove('sobre'); }));
  drop.addEventListener('drop', (e) => escolher(e.dataTransfer.files[0]));

  // Evita que soltar uma foto fora da área abra a imagem no navegador.
  ['dragover', 'drop'].forEach((ev) => window.addEventListener(ev, (e) => e.preventDefault()));

  const kb = (n) => (n >= 1048576 ? (n / 1048576).toFixed(2) + ' MB' : (n / 1024).toFixed(1) + ' KB');

  function mostrar(ok, titulo, corpo) {
    resultado.className = ok ? 'ok' : 'erro';
    resultado.replaceChildren();
    const h = document.createElement('h2');
    h.textContent = titulo;
    resultado.append(h);
    if (corpo) resultado.append(corpo);
  }

  function figura(rotulo, v, versao) {
    const fig = document.createElement('figure');
    const img = document.createElement('img');
    img.src = v.url + '?v=' + versao;
    img.alt = rotulo;
    const cap = document.createElement('figcaption');
    cap.textContent = `${rotulo}: ${v.largura}×${v.altura} · ${kb(v.bytes)} · `;
    const a = document.createElement('a');
    a.href = v.url; a.textContent = v.url; a.target = '_blank'; a.rel = 'noopener';
    cap.append(a);
    fig.append(img, cap);
    return fig;
  }

  form.addEventListener('submit', (e) => {
    e.preventDefault();
    if (!arquivo) { mostrar(false, 'Escolha uma foto primeiro.'); return; }

    const seg = ['entidade', 'identificador', 'recurso'].map((id) => $(id).value.trim());
    if (seg.some((s) => !/^[A-Za-z0-9._-]{1,128}$/.test(s) || s === '.' || s === '..')) {
      mostrar(false, 'Entidade, identificador e recurso aceitam só letras, números, "-", "_" e ".".');
      return;
    }
    const t = $('tamanho').value.trim();
    const url = '/res/' + seg.map(encodeURIComponent).join('/') + (t ? '/' + encodeURIComponent(t) : '');

    const fd = new FormData();
    fd.append('file', arquivo, arquivo.name);

    const xhr = new XMLHttpRequest();
    xhr.open('POST', url);
    xhr.responseType = 'json';
    xhr.upload.onprogress = (ev) => {
      if (ev.lengthComputable) progresso.value = (ev.loaded / ev.total) * 100;
    };
    xhr.onloadstart = () => { enviar.disabled = true; progresso.value = 0; progresso.classList.remove('oculto'); };
    xhr.onloadend = () => { enviar.disabled = false; progresso.classList.add('oculto'); };
    xhr.onerror = () => mostrar(false, 'Falha de rede ao enviar.');
    xhr.onload = () => {
      const r = xhr.response;
      if (xhr.status >= 200 && xhr.status < 300 && r && r.ok) {
        const box = document.createElement('div');
        if (r.reduzida) {
          const p = document.createElement('p');
          p.textContent = 'A imagem passava de 2 MB (ou foi redimensionada) e foi reduzida automaticamente.';
          box.append(p);
        }
        const g = document.createElement('div');
        g.className = 'variantes';
        g.append(figura('Padrão', r.padrao, r.versao), figura('Miniatura', r.miniatura, r.versao));
        box.append(g);
        mostrar(true, r.criada ? 'Foto criada' : 'Foto sobrescrita', box);
      } else {
        mostrar(false, (r && r.erro) || `Erro ${xhr.status}`);
      }
    };
    xhr.send(fd);
  });
})();
