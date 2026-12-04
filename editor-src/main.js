const el = id => document.getElementById(id);
const status = el('status'), notice = el('notice'), save = el('save'), copy = el('copy');
let editor, revision, canSave = false, reason = '', name = '', busy = false, version = 0, saved = 0, cellPending = false;
function show(text = '') { notice.textContent = text; notice.hidden = !text; }
function controls() { save.disabled = !editor || !canSave || busy || !dirty(); copy.disabled = !editor || busy; }
function markChanged() {
  ++version;
  if (!busy) status.textContent = '有未保存的更改';
  status.classList.add('dirty');
  controls();
}
function dirty() { return saved !== version || cellPending; }
function cellEditing(pending) {
  if (cellPending === pending) return;
  cellPending = pending;
  if (!busy) {
    status.textContent = dirty() ? '有未保存的更改' : canSave ? '无未保存的更改' : '仅可下载副本';
    status.classList.toggle('dirty', dirty());
  }
  controls();
}
window.addEventListener('beforeunload', event => { if (dirty() || busy) { event.preventDefault(); event.returnValue = ''; } });
async function request(route, init) {
  const res = await fetch(`/api/${route}`, { ...init, credentials: 'same-origin', redirect: 'error', cache: 'no-store' });
  if (!res.ok) {
    const body = await res.json().catch(() => ({}));
    if (res.status === 409 && body.code === 'SOURCE_CHANGED') throw new Error('原文件或其他编辑窗口已有更新；请下载副本，再重新打开原文件。');
    if (res.status === 401 || res.status === 403) throw new Error('编辑会话已失效。请从 Tern 重新打开文件。');
    throw Object.assign(new Error(body.error || `请求失败（${res.status}）。`), { code: body.code });
  }
  return res;
}
function attachmentName(header) {
  const encoded = /filename\*=UTF-8''([^;]+)/i.exec(header ?? '');
  if (encoded) return decodeURIComponent(encoded[1]);
  return /filename="([^"]+)"/i.exec(header ?? '')?.[1] ?? name;
}
async function submit(action) {
  if (busy || !editor || (action === 'save' && (!canSave || !dirty()))) return;
  busy = true; controls(); show(reason); status.textContent = action === 'save' ? '正在保存…' : '正在生成副本…';
  try {
    const snapshot = await editor.snapshot();
    const submitted = version;
    const res = await request(action, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ revision, snapshot }) });
    if (action === 'save') {
      const result = await res.json();
      if (result.ok !== true || !result.revision) throw new Error('未收到保存确认，请检查文件状态。');
      revision = result.revision; saved = submitted;
      status.textContent = dirty() ? '有未保存的更改' : '已保存到文件';
    } else {
      const url = URL.createObjectURL(await res.blob());
      const link = document.createElement('a');
      link.href = url; link.download = attachmentName(res.headers.get('Content-Disposition')); link.click();
      setTimeout(() => URL.revokeObjectURL(url), 60000);
      status.textContent = dirty() ? '副本已生成 · 原文件未保存' : '副本已生成';
    }
    status.classList.toggle('dirty', Boolean(dirty()));
  } catch (error) {
    if (action === 'save' && error.code === 'COPY_ONLY') {
      canSave = false;
      reason = error.message;
    }
    status.textContent = action === 'save' ? '文件未保存' : '下载失败';
    show(error.message || '操作失败。请保留编辑窗口并重试。');
  } finally { busy = false; controls(); }
}
save.addEventListener('click', () => submit('save'));
copy.addEventListener('click', () => submit('export'));
window.addEventListener('keydown', event => {
  if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 's') {
    event.preventDefault(); event.stopImmediatePropagation();
    if (!event.isComposing) void submit('save');
  }
}, true);
try {
  const session = await (await request('snapshot')).json();
  if (session.kind !== 'doc' && session.kind !== 'sheet') throw new Error('不是受支持的文档或工作簿。');
  revision = session.revision; name = session.name; canSave = session.canSave; reason = [session.reason, session.notice].filter(Boolean).join(' ');
  el('filename').textContent = name; el('filename').title = name; document.title = `${name} · Tern Office`;
  el('kind').textContent = session.kind === 'sheet' ? '表格' : '文档'; el('kind').className = session.kind;
  status.textContent = '正在加载编辑器…';
  const { open } = session.kind === 'sheet' ? await import('./sheet.js') : await import('./doc.js');
  editor = open(session, markChanged, cellEditing);
  controls(); show(reason); status.textContent = canSave ? '已打开' : '仅可下载副本';
  el('editor').setAttribute('aria-busy', 'false');
  setInterval(() => { request('ping').catch(() => show('无法连接本地编辑服务。请保留此窗口，连接恢复后重试。')); }, 45000);
} catch (error) {
  el('editor').setAttribute('aria-busy', 'false'); status.textContent = '打开失败'; show(error.message || '无法加载编辑器。请重新安装本地组件。');
}
