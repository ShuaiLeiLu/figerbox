import type { UserAccount } from './types';

interface AccountRecord {
  server: string;
  id: string;
  username: string;
  key?: CryptoKey;
  iv?: Uint8Array<ArrayBuffer>;
  session?: ArrayBuffer;
}

export const legacyUsername = (() => {
  const key = 'fingerbox_remember_creds';
  const saved = localStorage.getItem(key);
  localStorage.removeItem(key);
  try {
    const username: unknown = JSON.parse(saved ?? 'null')?.username;
    return typeof username === 'string' ? username : '';
  } catch {
    return '';
  }
})();

let database: Promise<IDBDatabase> | undefined;

function openDatabase() {
  database ??= new Promise<IDBDatabase>((resolve, reject) => {
    const req = indexedDB.open('fingerbox-accounts', 1);
    req.onupgradeneeded = () => {
      const accounts = req.result.createObjectStore('accounts', { keyPath: ['server', 'id'] });
      accounts.createIndex('server', 'server');
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  }).catch(error => { database = undefined; throw error; });
  return database;
}

async function access<T>(mode: IDBTransactionMode, action: (store: IDBObjectStore) => IDBRequest<T>) {
  const db = await openDatabase();
  return new Promise<T>((resolve, reject) => {
    const tx = db.transaction('accounts', mode);
    const req = action(tx.objectStore('accounts'));
    tx.oncomplete = () => resolve(req.result);
    tx.onabort = () => reject(tx.error ?? new Error('本机账号记录未能保存'));
  });
}

export async function savedAccounts(server: string) {
  const rows: AccountRecord[] = await access('readonly', store => store.index('server').getAll(server));
  return rows.map(({ id, username, session }) => ({ id, username, requiresLogin: !session }));
}

export async function rememberAccount(server: string, user: UserAccount, token: string) {
  const key = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const session = await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, new TextEncoder().encode(token));
  await access('readwrite', store => store.put({ server, id: user.id, username: user.username, key, iv, session }));
}

export async function readSavedToken(server: string, id: string) {
  const row: AccountRecord | undefined = await access('readonly', store => store.get([server, id]));
  if (!row?.session || !row.key || !row.iv) return '';
  const token = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: row.iv }, row.key, row.session);
  return new TextDecoder().decode(token);
}

export async function markAccountExpired(server: string, account: { id: string; username: string }) {
  await access('readwrite', store => store.put({ server, id: account.id, username: account.username }));
}

export async function forgetAccount(server: string, id: string) {
  await access('readwrite', store => store.delete([server, id]));
}
