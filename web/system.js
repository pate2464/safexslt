// The part of WASI (preview 1) that `sxsltproc` calls, on files in memory. There is no network and no disk behind it.
// https://github.com/WebAssembly/WASI/blob/main/legacy/preview1/docs.md

const OK = 0, BAD_FILE = 8, EXISTS = 20, INVALID = 28, IS_DIRECTORY = 31, NOT_FOUND = 44, NOT_A_DIRECTORY = 54;
const CHARACTER_DEVICE = 2, DIRECTORY = 3, REGULAR_FILE = 4;
// The directories that are open from the start: relative and absolute names lead to the same files.
const ROOTS = { 3: ".", 4: "/" };

/** Thrown to leave the program when it calls `proc_exit`. */
export class Exit extends Error {
  constructor(status) {
    super(`exit ${status}`);
    this.status = status;
  }
}

/** A file that grows in steps, so that many small writes stay fast. */
class Store {
  constructor(bytes = new Uint8Array(0)) {
    this.buffer = bytes;
    this.length = bytes.length;
    this.changed = false;
  }
  write(at, bytes) {
    const end = at + bytes.length;
    if (end > this.buffer.length || !this.changed) {
      // The first write copies: the bytes may belong to the caller.
      const larger = new Uint8Array(Math.max(end, this.buffer.length * 2, 4096));
      larger.set(this.buffer.subarray(0, this.length));
      this.buffer = larger;
    }
    this.buffer.set(bytes, at);
    this.length = Math.max(this.length, end);
    this.changed = true;
  }
  bytes() {
    return this.buffer.subarray(0, this.length);
  }
}

/**
 * `xsl:sort` with `lang` follows the languages that a system has installed, and looks for them under these names. The rules
 * for all of them are in the program, so every language that the browser knows counts as installed.
 */
function knowsLanguage(path) {
  const [, language, country] = /^usr\/share\/locale\/([a-z]+)(?:_([A-Z]+))?\.UTF-8$/.exec(path) ?? [];
  try {
    return language !== undefined && Intl.Collator.supportedLocalesOf([country ? `${language}-${country}` : language]).length > 0;
  } catch {
    return false; // not a language tag
  }
}

const clean = (name) => {
  const parts = [];
  for (const part of name.split("/")) {
    if (part === "..") parts.pop();
    else if (part !== "" && part !== ".") parts.push(part);
  }
  return parts.join("/");
};

export class System {
  memory; // set once the instance exists

  constructor(args, files) {
    const encoder = new TextEncoder();
    const args0 = args.map((a) => encoder.encode(a + "\0"));
    this.files = new Map([...files].map(([name, bytes]) => [clean(name), new Store(bytes)]));
    this.folders = new Set([""]);
    for (const name of this.files.keys()) this.#addFolders(name);
    this.open = new Map([0, 1, 2].map((fd) => [fd, { store: new Store(), at: 0, device: true }]));
    const calls = {
      args_sizes_get: (count, size) => this.#sizes(args0, count, size),
      args_get: (pointers, text) => this.#list(args0, pointers, text),
      environ_sizes_get: (count, size) => this.#sizes([], count, size),
      environ_get: () => OK,
      random_get: (at, length) => {
        for (let i = 0; i < length; i += 65536) crypto.getRandomValues(this.#bytes(at + i, Math.min(65536, length - i)));
        return OK;
      },
      clock_time_get: (id, _precision, at) => {
        const ms = id === 0 ? Date.now() : performance.now();
        this.#view().setBigUint64(at, BigInt(Math.round(ms * 1e6)), true);
        return OK;
      },
      proc_exit: (status) => {
        throw new Exit(status);
      },
      fd_close: (fd) => (this.open.delete(fd) ? OK : BAD_FILE),
      fd_read: (fd, vectors, count, read) => this.#transfer(fd, vectors, count, read, false),
      fd_write: (fd, vectors, count, written) => this.#transfer(fd, vectors, count, written, true),
      fd_prestat_get: (fd, at) => {
        if (!(fd in ROOTS)) return BAD_FILE;
        this.#view().setUint32(at, 0, true);
        this.#view().setUint32(at + 4, ROOTS[fd].length, true);
        return OK;
      },
      fd_prestat_dir_name: (fd, at, length) => {
        if (!(fd in ROOTS)) return BAD_FILE;
        this.#bytes(at, length).set(encoder.encode(ROOTS[fd]).subarray(0, length));
        return OK;
      },
      fd_fdstat_get: (fd, at) => {
        const kind = this.#kind(fd);
        if (kind === undefined) return BAD_FILE;
        this.#bytes(at, 24).fill(0);
        this.#view().setUint8(at, kind);
        // Every right: the files are only in memory.
        this.#bytes(at + 8, 16).fill(0xff);
        return OK;
      },
      fd_filestat_get: (fd, at) => {
        const kind = this.#kind(fd);
        if (kind === undefined) return BAD_FILE;
        return this.#stat(at, kind, this.open.get(fd)?.store?.length ?? 0);
      },
      path_filestat_get: (root, _flags, name, length, at) => {
        const path = this.#path(root, name, length);
        if (this.files.has(path)) return this.#stat(at, REGULAR_FILE, this.files.get(path).length);
        if (this.folders.has(path)) return this.#stat(at, DIRECTORY, 0);
        return knowsLanguage(path) ? this.#stat(at, DIRECTORY, 0) : NOT_FOUND;
      },
      path_create_directory: (root, name, length) => {
        const path = this.#path(root, name, length);
        if (this.files.has(path) || this.folders.has(path)) return EXISTS;
        if (!this.folders.has(parent(path))) return NOT_FOUND;
        this.folders.add(path);
        return OK;
      },
      path_open: (root, _dirflags, name, length, how, _rights, _inheriting, flags, result) => {
        const path = this.#path(root, name, length);
        const [create, folder, exclusive, truncate] = [how & 1, how & 2, how & 4, how & 8];
        let opened;
        if (this.folders.has(path)) {
          if (create || truncate) return IS_DIRECTORY;
          opened = { path };
        } else {
          if (folder) return this.files.has(path) ? NOT_A_DIRECTORY : NOT_FOUND;
          if (this.files.has(path) && create && exclusive) return EXISTS;
          if (!this.files.has(path) && !create) return NOT_FOUND;
          if (!this.folders.has(parent(path))) return NOT_FOUND;
          if (!this.files.has(path) || truncate) {
            const empty = new Store();
            empty.changed = true;
            this.files.set(path, empty);
          }
          opened = { store: this.files.get(path), at: 0, append: (flags & 1) !== 0 };
        }
        let fd = 5;
        while (this.open.has(fd)) fd += 1;
        this.open.set(fd, opened);
        this.#view().setUint32(result, fd, true);
        return OK;
      },
    };
    // A call that a later build makes and that is missing here is an error of the module's start, with its name.
    this.calls = calls;
  }

  /** What was written to standard output (1) or standard error (2). */
  written(fd) {
    return this.open.get(fd)?.store.bytes() ?? new Uint8Array(0);
  }

  /** The files that the run made or changed, by name. */
  changed() {
    return Object.fromEntries([...this.files].filter(([, f]) => f.changed).map(([name, f]) => [name, f.bytes()]));
  }

  // The memory moves when it grows, so views are made for each use.
  #view() {
    return new DataView(this.memory.buffer);
  }
  #bytes(at, length) {
    return new Uint8Array(this.memory.buffer, at, length);
  }
  #path(root, name, length) {
    const text = new TextDecoder().decode(this.#bytes(name, length));
    const folder = this.open.get(root)?.path;
    return clean(folder ? `${folder}/${text}` : text);
  }
  #addFolders(name) {
    for (let folder = parent(name); folder; folder = parent(folder)) this.folders.add(folder);
  }
  #kind(fd) {
    if (fd in ROOTS) return DIRECTORY;
    const opened = this.open.get(fd);
    if (!opened) return undefined;
    return opened.device ? CHARACTER_DEVICE : opened.store ? REGULAR_FILE : DIRECTORY;
  }
  #sizes(list, count, size) {
    this.#view().setUint32(count, list.length, true);
    this.#view().setUint32(size, list.reduce((sum, item) => sum + item.length, 0), true);
    return OK;
  }
  #list(list, pointers, text) {
    for (const item of list) {
      this.#view().setUint32(pointers, text, true);
      this.#bytes(text, item.length).set(item);
      pointers += 4;
      text += item.length;
    }
    return OK;
  }
  #stat(at, kind, size) {
    this.#bytes(at, 64).fill(0);
    this.#view().setUint8(at + 16, kind);
    this.#view().setBigUint64(at + 24, 1n, true);
    this.#view().setBigUint64(at + 32, BigInt(size), true);
    return OK;
  }
  #transfer(fd, vectors, count, result, writes) {
    const file = this.open.get(fd);
    if (!file) return BAD_FILE;
    if (!file.store) return IS_DIRECTORY;
    if (count < 0) return INVALID;
    let total = 0;
    for (let i = 0; i < count; i++) {
      const at = this.#view().getUint32(vectors + 8 * i, true);
      const length = this.#view().getUint32(vectors + 8 * i + 4, true);
      if (writes) {
        if (file.append) file.at = file.store.length;
        file.store.write(file.at, this.#bytes(at, length));
        file.at += length;
        total += length;
      } else {
        const part = file.store.bytes().subarray(file.at, file.at + length);
        this.#bytes(at, part.length).set(part);
        file.at += part.length;
        total += part.length;
        if (part.length < length) break;
      }
    }
    this.#view().setUint32(result, total, true);
    return OK;
  }
}

const parent = (path) => path.slice(0, Math.max(path.lastIndexOf("/"), 0));
