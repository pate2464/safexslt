export type Data = string | Uint8Array | ArrayBuffer;

export interface Options {
  /** Values of global `xsl:param`s, taken as text. Safe for text from outside. */
  params?: Record<string, string | number | boolean>;
  /** Values of global `xsl:param`s as XPath expressions. Not for text from outside. */
  xpathParams?: Record<string, string>;
  /** Other files the run may read, by name: for `xsl:import`, `xsl:include`, `document()` and DTDs. */
  files?: Record<string, Data>;
  /** Read the input as HTML. */
  html?: boolean;
  /** Replace the `xi:include` elements of the input first. */
  xinclude?: boolean;
  /** The answers of the specifications where libxslt is wrong. */
  fixed?: boolean;
}

export interface Run {
  /** The exit status of the command, 0 when everything went well. */
  status: number;
  /** The result as text. */
  readonly output: string;
  /** The result in the encoding that the stylesheet asks for. */
  bytes: Uint8Array;
  /** Errors, warnings and the texts of `xsl:message`. */
  messages: string;
  /** The files that the stylesheet wrote, with `exsl:document` for example. */
  files: Record<string, Uint8Array>;
}

export interface Result extends Run {
  ok: boolean;
}

export class Xslt {
  constructor(module: WebAssembly.Module);
  transform(stylesheet: Data, input: Data, options?: Options): Result;
  command(args: string[], files?: Record<string, Data>): Run;
}

export function load(source?: BufferSource | Response | WebAssembly.Module): Promise<Xslt>;
