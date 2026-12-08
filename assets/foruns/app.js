// Yin Yang Fóruns — SDK do Firebase carregado do gstatic; toda a interface é montada com textContent (sem innerHTML).
const V = "13.4.0";
const B = "https://www.gstatic.com/firebasejs/" + V + "/";
const { initializeApp } = await import(B + "firebase-app.js");
const A = await import(B + "firebase-auth.js");
const F = await import(B + "firebase-firestore.js");

const firebaseConfig = {
  apiKey: "AIzaSyBEXEVdxjTatdkVp6kfld325HFdKdJpHHc",
  authDomain: "yinyangforuns.firebaseapp.com",
  projectId: "yinyangforuns",
  storageBucket: "yinyangforuns.firebasestorage.app",
  messagingSenderId: "899179227927",
  appId: "1:899179227927:web:b4be7a593e3d85fafde552"
};
const DOMINIO = "@yinyangforuns.web.app";

const app = initializeApp(firebaseConfig);
// Sem popupRedirectResolver: não abre iframe nem carrega scripts do Google; só e-mail/senha.
const auth = A.initializeAuth(app, { persistence: [A.indexedDBLocalPersistence, A.browserLocalPersistence] });
const db = F.initializeFirestore(app, { experimentalAutoDetectLongPolling: true });

const $app = document.getElementById("app");
const $user = document.getElementById("user");
let me = null;      // { uid, nome }
let isAdmin = false;
let lastCursor = null;

function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  for (const k in (props || {})) {
    const v = props[k];
    if (k === "class") el.className = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (v !== false && v != null) el[k] = v;
  }
  for (const c of kids.flat()) if (c != null && c !== false) el.append(c.nodeType ? c : document.createTextNode(String(c)));
  return el;
}
function toast(msg) {
  const t = document.getElementById("toast");
  t.textContent = msg; t.classList.add("on");
  clearTimeout(toast.t); toast.t = setTimeout(() => t.classList.remove("on"), 2800);
}
function when(ts) { try { return ts.toDate().toLocaleString("pt-BR"); } catch (e) { return "agora"; } }
function clear(el) { while (el.firstChild) el.removeChild(el.firstChild); }
function authError(e) {
  const c = (e && e.code) || "";
  if (c.includes("email-already-in-use")) return "Esse usuário já existe.";
  if (c.includes("invalid-credential") || c.includes("wrong-password") || c.includes("user-not-found") || c.includes("invalid-login")) return "Usuário ou senha incorretos.";
  if (c.includes("weak-password")) return "Senha fraca: use pelo menos 6 caracteres.";
  if (c.includes("network")) return "Sem conexão com a internet.";
  if (c.includes("operation-not-allowed")) return "Login por e-mail/senha não está ativado no Firebase.";
  if (c.includes("too-many-requests")) return "Muitas tentativas. Espere um pouco.";
  return "Algo deu errado. Tente de novo.";
}
function dbError(e) {
  const c = (e && e.code) || "";
  if (c.includes("permission-denied")) return "Sem permissão para isso.";
  if (c.includes("unavailable") || c.includes("network")) return "Sem conexão com a internet.";
  return "Algo deu errado. Tente de novo.";
}

// ---------- imagem: reduz e converte para JPEG (data URL) ----------
async function prepareImage(file) {
  if (!file || !file.type.startsWith("image/")) throw new Error("Escolha uma imagem.");
  const bmp = await createImageBitmap(file);
  let max = 1024;
  for (let round = 0; round < 6; round++) {
    const s = Math.min(1, max / Math.max(bmp.width, bmp.height));
    const c = document.createElement("canvas");
    c.width = Math.max(1, Math.round(bmp.width * s)); c.height = Math.max(1, Math.round(bmp.height * s));
    const x = c.getContext("2d");
    x.fillStyle = "#fff"; x.fillRect(0, 0, c.width, c.height);
    x.drawImage(bmp, 0, 0, c.width, c.height);
    for (const q of [0.8, 0.65, 0.5]) {
      const url = c.toDataURL("image/jpeg", q);
      if (url.length < 650000) return url;
    }
    max = Math.round(max * 0.75);
  }
  throw new Error("Imagem grande demais.");
}
function imagePicker() {
  let data = null;
  const prev = h("div", { class: "preview" });
  const input = h("input", { type: "file", accept: "image/*", onchange: async () => {
    clear(prev); data = null;
    const f = input.files[0]; if (!f) return;
    try {
      data = await prepareImage(f);
      prev.append(h("img", { src: data, alt: "prévia" }), h("button", { type: "button", class: "ghost small", onclick: () => { data = null; input.value = ""; clear(prev); } }, "Remover"));
    } catch (e) { toast(e.message || "Não consegui usar essa imagem."); input.value = ""; }
  } });
  return { el: h("div", null, h("label", null, "Imagem (opcional)"), input, prev), get: () => data, reset: () => { data = null; input.value = ""; clear(prev); } };
}
async function showImage(imgId, into) {
  try {
    const s = await F.getDoc(F.doc(db, "imagens", imgId));
    const d = s.exists() ? s.data().dados : null;
    if (typeof d === "string" && d.startsWith("data:image/jpeg;base64,")) into.append(h("img", { class: "pic", src: d, alt: "imagem" }));
  } catch (e) { /* sem imagem */ }
}

// ---------- cabeçalho ----------
function renderUser() {
  clear($user);
  if (me) $user.append(h("span", null, "@" + me.nome + (isAdmin ? " ★" : "")), h("button", { class: "ghost small", onclick: () => A.signOut(auth) }, "Sair"));
  else $user.append(h("a", { class: "btn small", href: "#/entrar" }, "Entrar"));
}

// ---------- telas ----------
async function viewList(more) {
  if (!more) { clear($app); lastCursor = null; $app.append(h("div", { class: "row" }, h("h1", null, "Ajuda e conversa"), h("a", { class: "btn", href: "#/novo" }, "Novo post"))); }
  const box = $app.querySelector("#list") || $app.appendChild(h("div", { id: "list" }));
  const old = $app.querySelector("#more"); if (old) old.remove();
  try {
    const parts = [F.collection(db, "posts"), F.orderBy("criado", "desc")];
    if (lastCursor) parts.push(F.startAfter(lastCursor));
    parts.push(F.limit(20));
    const snap = await F.getDocs(F.query(...parts));
    if (snap.empty && !lastCursor) box.append(h("p", { class: "muted" }, "Ainda não tem posts. Seja o primeiro a perguntar!"));
    snap.forEach(d => {
      const p = d.data();
      box.append(h("a", { class: "card", href: "#/post/" + d.id },
        h("h2", null, p.titulo), h("div", { class: "muted" }, "@" + p.autorNome + " · " + when(p.criado) + (p.imagemId ? " · 📷" : "")),
        p.texto ? h("p", null, p.texto.length > 140 ? p.texto.slice(0, 140) + "…" : p.texto) : null));
    });
    if (snap.size === 20) {
      lastCursor = snap.docs[snap.docs.length - 1];
      $app.append(h("button", { id: "more", class: "ghost", onclick: () => viewList(true) }, "Carregar mais"));
    }
  } catch (e) { box.append(h("p", { class: "err" }, dbError(e))); }
}

function viewAuth() {
  clear($app);
  let criar = false;
  const err = h("p", { class: "err" });
  const nome = h("input", { autocomplete: "username", autocapitalize: "none", maxLength: 20, placeholder: "usuário (a-z, 0-9, _)" });
  const senha = h("input", { type: "password", autocomplete: "current-password", placeholder: "senha" });
  const titulo = h("h1", null, "Entrar");
  const ok = h("button", { type: "submit" }, "Entrar");
  const troca = h("button", { type: "button", class: "ghost", onclick: () => {
    criar = !criar; titulo.textContent = criar ? "Criar conta" : "Entrar";
    ok.textContent = criar ? "Criar conta" : "Entrar"; troca.textContent = criar ? "Já tenho conta" : "Criar conta"; err.textContent = "";
  } }, "Criar conta");
  const form = h("form", { onsubmit: async (ev) => {
    ev.preventDefault(); err.textContent = "";
    const n = nome.value.trim().toLowerCase();
    if (!/^[a-z0-9_]{3,20}$/.test(n)) { err.textContent = "Usuário: 3 a 20 letras minúsculas, números ou _."; return; }
    if (senha.value.length < 6) { err.textContent = "A senha precisa de pelo menos 6 caracteres."; return; }
    ok.disabled = true;
    try {
      if (criar) await A.createUserWithEmailAndPassword(auth, n + DOMINIO, senha.value);
      else await A.signInWithEmailAndPassword(auth, n + DOMINIO, senha.value);
      location.hash = "#/";
    } catch (e) { err.textContent = authError(e); }
    ok.disabled = false;
  } }, h("label", null, "Usuário"), nome, h("label", null, "Senha"), senha, err, h("div", { class: "row" }, ok, troca));
  $app.append(titulo, form, h("p", { class: "muted" }, "Só usuário e senha. Não há recuperação de senha: anote a sua."));
}

function viewNew() {
  if (!me) { location.hash = "#/entrar"; return; }
  clear($app);
  const err = h("p", { class: "err" });
  const t = h("input", { maxLength: 120, placeholder: "Qual é a sua dúvida?" });
  const x = h("textarea", { maxLength: 5000, placeholder: "Explique com detalhes…" });
  const pic = imagePicker();
  const ok = h("button", { type: "submit" }, "Publicar");
  const form = h("form", { onsubmit: async (ev) => {
    ev.preventDefault(); err.textContent = "";
    if (!t.value.trim()) { err.textContent = "Coloque um título."; return; }
    ok.disabled = true;
    try {
      const batch = F.writeBatch(db);
      const postRef = F.doc(F.collection(db, "posts"));
      const data = { titulo: t.value.trim(), texto: x.value.trim(), autorNome: me.nome, autorUid: me.uid, criado: F.serverTimestamp() };
      if (pic.get()) {
        const imgRef = F.doc(F.collection(db, "imagens"));
        batch.set(imgRef, { dados: pic.get(), autorUid: me.uid, criado: F.serverTimestamp() });
        data.imagemId = imgRef.id;
      }
      batch.set(postRef, data);
      await batch.commit();
      location.hash = "#/post/" + postRef.id;
    } catch (e) { err.textContent = dbError(e); ok.disabled = false; }
  } }, h("label", null, "Título"), t, h("label", null, "Texto"), x, pic.el, err, h("div", { class: "row" }, ok, h("a", { class: "btn ghost", href: "#/" }, "Cancelar")));
  $app.append(h("h1", null, "Novo post"), form);
}

async function viewPost(id) {
  clear($app);
  $app.append(h("p", null, h("a", { href: "#/" }, "← Voltar")));
  let snap;
  try { snap = await F.getDoc(F.doc(db, "posts", id)); } catch (e) { $app.append(h("p", { class: "err" }, dbError(e))); return; }
  if (!snap.exists()) { $app.append(h("p", null, "Esse post não existe mais.")); return; }
  const p = snap.data();
  const head = h("div", null, h("h1", null, p.titulo), h("div", { class: "muted" }, "@" + p.autorNome + " · " + when(p.criado)), h("div", { class: "body" }, p.texto));
  $app.append(head);
  if (p.imagemId) showImage(p.imagemId, head);
  if (me && (me.uid === p.autorUid || isAdmin)) {
    $app.append(h("button", { class: "ghost small", onclick: async (ev) => {
      if (!confirm("Apagar este post e os comentários?")) return;
      ev.target.disabled = true;
      try {
        const cs = await F.getDocs(F.collection(db, "posts", id, "comentarios"));
        for (const c of cs.docs) {
          const cd = c.data();
          await F.deleteDoc(c.ref);
          if (cd.imagemId) { try { await F.deleteDoc(F.doc(db, "imagens", cd.imagemId)); } catch (e) {} }
        }
        await F.deleteDoc(snap.ref);
        if (p.imagemId) { try { await F.deleteDoc(F.doc(db, "imagens", p.imagemId)); } catch (e) {} }
        location.hash = "#/";
      } catch (e) { toast(dbError(e)); ev.target.disabled = false; }
    } }, "Apagar post"));
  }
  $app.append(h("h1", null, "Comentários"));
  const list = h("div");
  $app.append(list);
  async function loadComments() {
    clear(list);
    try {
      const cs = await F.getDocs(F.query(F.collection(db, "posts", id, "comentarios"), F.orderBy("criado", "asc"), F.limit(200)));
      if (cs.empty) list.append(h("p", { class: "muted" }, "Nenhum comentário ainda."));
      cs.forEach(c => {
        const d = c.data();
        const el = h("div", { class: "cmt" }, h("div", { class: "muted" }, "@" + d.autorNome + " · " + when(d.criado)), h("div", { class: "body" }, d.texto));
        if (d.imagemId) showImage(d.imagemId, el);
        if (me && (me.uid === d.autorUid || me.uid === p.autorUid || isAdmin)) {
          el.append(h("button", { class: "ghost small", onclick: async () => {
            if (!confirm("Apagar este comentário?")) return;
            try { await F.deleteDoc(c.ref); if (d.imagemId) { try { await F.deleteDoc(F.doc(db, "imagens", d.imagemId)); } catch (e) {} } loadComments(); } catch (e) { toast(dbError(e)); }
          } }, "Apagar"));
        }
        list.append(el);
      });
    } catch (e) { list.append(h("p", { class: "err" }, dbError(e))); }
  }
  loadComments();
  if (!me) { $app.append(h("p", null, h("a", { class: "btn", href: "#/entrar" }, "Entre para comentar"))); return; }
  const err = h("p", { class: "err" });
  const x = h("textarea", { maxLength: 2000, placeholder: "Escreva um comentário…" });
  const pic = imagePicker();
  const ok = h("button", { type: "submit" }, "Comentar");
  $app.append(h("form", { onsubmit: async (ev) => {
    ev.preventDefault(); err.textContent = "";
    if (!x.value.trim() && !pic.get()) { err.textContent = "Escreva algo ou mande uma imagem."; return; }
    ok.disabled = true;
    try {
      const batch = F.writeBatch(db);
      const cRef = F.doc(F.collection(db, "posts", id, "comentarios"));
      const data = { texto: x.value.trim(), autorNome: me.nome, autorUid: me.uid, criado: F.serverTimestamp() };
      if (pic.get()) {
        const imgRef = F.doc(F.collection(db, "imagens"));
        batch.set(imgRef, { dados: pic.get(), autorUid: me.uid, criado: F.serverTimestamp() });
        data.imagemId = imgRef.id;
      }
      batch.set(cRef, data);
      await batch.commit();
      x.value = ""; pic.reset(); loadComments();
    } catch (e) { err.textContent = dbError(e); }
    ok.disabled = false;
  } }, x, pic.el, err, ok));
}

// ---------- rotas ----------
function route() {
  const hsh = location.hash || "#/";
  window.scrollTo(0, 0);
  let m;
  if (hsh === "#/entrar") viewAuth();
  else if (hsh === "#/novo") viewNew();
  else if ((m = hsh.match(/^#\/post\/([A-Za-z0-9]{1,40})$/))) viewPost(m[1]);
  else viewList(false);
}
window.addEventListener("hashchange", route);

A.onAuthStateChanged(auth, async (u) => {
  me = null; isAdmin = false;
  if (u && u.email && u.email.endsWith(DOMINIO)) {
    me = { uid: u.uid, nome: u.email.slice(0, -DOMINIO.length) };
    try { isAdmin = (await F.getDoc(F.doc(db, "admins", u.uid))).exists(); } catch (e) {}
  }
  renderUser();
  route();
});
