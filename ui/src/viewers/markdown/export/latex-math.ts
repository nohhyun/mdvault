import { escape, TEXT } from "./latex";

const words = (text: string) => new Set(text.trim().split(/\s+/).map((name) => `\\${name}`));

/** Without arguments. The same in KaTeX and in LaTeX with amsmath and amssymb: `\empty`, for one, isn't. */
const SYMBOLS = words(`
  alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi pi rho sigma tau upsilon phi chi psi omega
  varepsilon vartheta varpi varrho varsigma varphi varkappa digamma Gamma Delta Theta Lambda Xi Pi Sigma Upsilon Phi Psi
  Omega varGamma varDelta varTheta varLambda varXi varPi varSigma varUpsilon varPhi varPsi varOmega aleph beth gimel daleth
  hbar hslash ell imath jmath wp Re Im Bbbk mho Finv Game eth partial nabla infty forall exists nexists neg lnot top bot
  emptyset varnothing angle measuredangle sphericalangle prime backprime triangle triangledown vartriangle square Box
  Diamond lozenge blacksquare blacktriangle blacktriangledown blacklozenge bigstar flat natural sharp clubsuit diamondsuit
  heartsuit spadesuit checkmark dagger ddagger dag ddag complement surd backslash therefore because
  pm mp times div cdot ast star circ bullet cap cup uplus sqcap sqcup vee wedge lor land setminus smallsetminus wr amalg
  oplus ominus otimes oslash odot bigcirc diamond bigtriangleup bigtriangledown triangleleft triangleright lhd rhd unlhd
  unrhd dotplus Cap Cup barwedge veebar doublebarwedge boxminus boxplus boxdot boxtimes divideontimes ltimes rtimes
  leftthreetimes rightthreetimes curlywedge curlyvee circleddash circledast circledcirc centerdot intercal
  leq le geq ge neq ne equiv sim simeq approx cong asymp doteq propto models vdash dashv perp mid nmid parallel nparallel
  smile frown bowtie Join in ni owns notin subset supset subseteq supseteq subsetneq supsetneq nsubseteq nsupseteq subseteqq
  supseteqq subsetneqq supsetneqq Subset Supset sqsubset sqsupset sqsubseteq sqsupseteq prec succ preceq succeq nprec nsucc
  npreceq nsucceq preccurlyeq succcurlyeq precsim succsim precapprox succapprox ll gg lll ggg leqq geqq leqslant geqslant
  lesssim gtrsim lessapprox gtrapprox lessdot gtrdot lessgtr gtrless lesseqgtr gtreqless nless ngtr nleq ngeq lneq gneq
  lneqq gneqq lnsim gnsim nsim ncong approxeq thicksim thickapprox backsim eqsim eqcirc circeq triangleq bumpeq Bumpeq
  doteqdot Doteq fallingdotseq risingdotseq trianglelefteq trianglerighteq vartriangleleft vartriangleright ntriangleleft
  ntriangleright ntrianglelefteq ntrianglerighteq vDash Vdash Vvdash nvdash nvDash nVdash nVDash between pitchfork varpropto
  leftarrow gets rightarrow to leftrightarrow Leftarrow Rightarrow Leftrightarrow longleftarrow longrightarrow
  longleftrightarrow Longleftarrow Longrightarrow Longleftrightarrow iff implies impliedby mapsto longmapsto uparrow
  downarrow updownarrow Uparrow Downarrow Updownarrow nearrow searrow swarrow nwarrow hookleftarrow hookrightarrow
  leftharpoonup leftharpoondown rightharpoonup rightharpoondown rightleftharpoons leftrightharpoons upharpoonleft
  upharpoonright downharpoonleft downharpoonright nleftarrow nrightarrow nLeftarrow nRightarrow nleftrightarrow
  nLeftrightarrow leftleftarrows rightrightarrows leftrightarrows rightleftarrows upuparrows downdownarrows
  twoheadleftarrow twoheadrightarrow leftarrowtail rightarrowtail Lleftarrow Rrightarrow curvearrowleft curvearrowright
  circlearrowleft circlearrowright Lsh Rsh multimap rightsquigarrow leadsto leftrightsquigarrow dashleftarrow dashrightarrow
  sum prod coprod int iint iiint oint bigcap bigcup bigsqcup bigvee bigwedge biguplus bigoplus bigotimes bigodot
  limits nolimits arcsin arccos arctan arg cos cosh cot coth csc deg det dim exp gcd hom inf ker lg lim liminf limsup ln log
  max min Pr sec sin sinh sup tan tanh injlim projlim varinjlim varprojlim varliminf varlimsup
  ldots cdots vdots ddots dots dotsc dotsb dotsm dotsi dotso colon bmod not langle rangle lvert rvert lVert rVert vert Vert
  lfloor rfloor lceil rceil lbrace rbrace lbrack rbrack ulcorner urcorner llcorner lrcorner
  quad qquad thinspace medspace thickspace negthinspace negmedspace negthickspace enspace
  displaystyle textstyle scriptstyle scriptscriptstyle , : ; ! { } | % & # _ $
`).add("\\ ");

const COMMANDS = new Map([
  ...[...words(`hat check tilde acute grave dot ddot dddot breve bar vec mathring widehat widetilde overline underline overbrace
    underbrace overrightarrow overleftarrow overleftrightarrow underrightarrow underleftarrow underleftrightarrow mathrm mathbf
    mathit mathsf mathtt mathbb mathcal mathfrak boldsymbol operatorname operatorname* mathop mathbin mathrel mathord mathopen
    mathclose mathpunct mathinner boxed phantom hphantom vphantom smash substack pmod pod mod sqrt xrightarrow xleftarrow`)]
    .map((name) => [name, 1] as const),
  ...[...words("frac dfrac tfrac cfrac binom dbinom tbinom overset underset stackrel")].map((name) => [name, 2] as const),
]);
/** These may have another argument in brackets before the usual one. */
const OPTIONAL = words("sqrt xrightarrow xleftarrow");
/** Fonts that have only these. LaTeX would print something else in place of the others. */
const LETTERS: Record<string, RegExp> = { "\\mathbb": /^\{[A-Z ]*\}$/, "\\mathcal": /^\{[A-Z ]*\}$/, "\\mathfrak": /^\{[A-Za-z ]*\}$/ };
const TEXTS = words("text textrm textbf textit textsf texttt textnormal");
const SIZES = words("big Big bigg Bigg bigl Bigl biggl Biggl bigr Bigr biggr Biggr bigm Bigm biggm Biggm");
const DELIMITERS = new Set([..."()[]|/.<>", ...words(`{ } | langle rangle lvert rvert lVert rVert vert Vert lfloor rfloor lceil
  rceil lbrace rbrace lbrack rbrack backslash uparrow downarrow updownarrow Uparrow Downarrow Updownarrow`)]);
/** `align` isn't here because of its numbers. */
const ENVIRONMENTS: Record<string, string> = {
  array: "array", matrix: "matrix", pmatrix: "pmatrix", bmatrix: "bmatrix", Bmatrix: "Bmatrix", vmatrix: "vmatrix", Vmatrix: "Vmatrix",
  smallmatrix: "smallmatrix", cases: "cases", aligned: "aligned", gathered: "gathered",
  // Only inside a formula here.
  split: "aligned", "align*": "aligned", "gather*": "gathered",
};

/**
 * Writes a formula that KaTeX accepts for LaTeX, or fails.
 *
 * KaTeX accepts much that would harm a LaTeX file, such as `\def\x{\input{...}}`. So nothing is copied:
 * the formula is read with the small grammar below, and written again from what is known here.
 */
export function toLatexMath(tex: string): string {
  return new Reader(tex).until(undefined, "none");
}

/** What may be used up to the end of a part: new lines, and columns too. */
type Rows = "none" | "lines" | "columns";

class Reader {
  #tokens: string[];

  constructor(tex: string) {
    this.#tokens = (tex.match(/\\(?:begin|end)\s*\{[^{}]*\}|\\operatorname\*|\\[a-zA-Z]+|\\?[^]/gu) ?? []).reverse();
  }

  #next(): string | undefined {
    const token = this.#tokens.pop();
    return token && /^\s$/.test(token) ? " " : token;
  }

  /** After any spaces, which mean nothing here. */
  #peek(): string | undefined {
    while (/^\s$/.test(this.#tokens.at(-1) ?? "")) this.#tokens.pop();
    return this.#tokens.at(-1);
  }

  until(end: string | undefined, rows: Rows): string {
    let out = "";
    for (;;) {
      const token = this.#next();
      if (token === end) return out;
      if (token === undefined) return refuse(`a missing ${end}`);
      if (token === "^" || token === "_") out += token + this.#argument();
      else if (token === " " || token === "'") out += token;
      else if (token === "&" && rows === "columns") out += token;
      else if (token === "\\hline" && rows === "columns") out += "\\hline ";
      else if (token === "\\\\" && rows !== "none") {
        // LaTeX would take these as part of the command.
        if (this.#peek() === "[" || this.#peek() === "*") refuse(`\\\\${this.#peek()}`);
        out += "\\\\ ";
      } else out += this.#atom(token);
    }
  }

  /** Always in braces, because LaTeX is stricter than KaTeX about leaving them out. */
  #argument(rows: Rows = "none"): string {
    this.#peek();
    const token = this.#next();
    if (token === undefined) return refuse("a missing argument");
    return `{${token === "{" ? this.until("}", rows) : this.#atom(token)}}`;
  }

  #atom(token: string): string {
    if (/^[0-9A-Za-z+\-*/=<>()[\]|.,:;!?~]$/.test(token)) return token;
    if (token === "{") return `{${this.until("}", "none")}}`;
    if (SYMBOLS.has(token)) return `${token} `;
    if (TEXTS.has(token)) return `${token}{${this.#text(token)}}`;
    if (SIZES.has(token)) return token + this.#delimiter();
    if (token === "\\left") {
      const open = this.#delimiter();
      return `\\left${open}${this.until("\\right", "none")}\\right${this.#delimiter()}`;
    }
    if (token === "\\middle") return `\\middle${this.#delimiter()}`;
    const count = COMMANDS.get(token);
    if (count) {
      let out = token;
      if (OPTIONAL.has(token) && this.#peek() === "[") {
        this.#next();
        const option = this.until("]", "none");
        // In a cell, LaTeX would take the columns of a matrix in here for its own.
        if (option.includes("&")) refuse(`${token}[…&…]`);
        out += `[{${option}}]`;
      }
      for (let i = 0; i < count; i++) {
        const argument = this.#argument(token === "\\substack" ? "lines" : "none");
        if (LETTERS[token]?.test(argument) === false) refuse(`${token}${argument}`);
        out += argument;
      }
      return out;
    }
    const begin = /^\\begin\s*(\{.*\})$/.exec(token)?.[1];
    const name = begin && Object.hasOwn(ENVIRONMENTS, begin.slice(1, -1)) ? ENVIRONMENTS[begin.slice(1, -1)] : undefined;
    if (name) return `\\begin{${name}}${this.#columns(name)}${this.until(`\\end${begin}`, "columns")}\\end{${name}}`;
    return refuse(token);
  }

  #delimiter(): string {
    this.#peek();
    const token = this.#next() ?? "";
    return DELIMITERS.has(token) ? `${token} ` : refuse(token);
  }

  #columns(name: string): string {
    const next = this.#peek();
    if (next === "[") refuse("[");
    if (name !== "array") return "";
    const columns = next === "{" ? this.#raw() : "";
    return /^[lcr| ]+$/.test(columns) ? `{${columns}}` : refuse(`{${columns}}`);
  }

  #text(command: string): string {
    const text = this.#peek() === "{" ? this.#raw() : refuse(command);
    return TEXT.test(text) && !/[\\{$%#&^_~]/.test(text) ? escape(text) : refuse(`${command}{${text}}`);
  }

  /** What is in braces, as it is. */
  #raw(): string {
    this.#next();
    let out = "";
    for (let token = this.#next(); token !== "}"; token = this.#next()) out += token ?? refuse("a missing }");
    return out;
  }
}

function refuse(what: string): never {
  throw new Error(what);
}
