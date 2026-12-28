import type french from "./languages/fr";

type French = typeof french;
export type Key = keyof French;
export type PluralForms = { other: string } & Partial<Record<Intl.LDMLPluralRule, string>>;

type Names<S> = S extends `${string}{${infer Name}}${infer Rest}` ? Name | Names<Rest> : never;
type VariablesOf<Entry> = Entry extends string ? Names<Entry> : Names<Entry[keyof Entry]>;
export type Variables<K extends Key> = K extends Key ? VariablesOf<French[K]> : never;
export type PluralKey = { [K in Key]: French[K] extends string ? never : K }[Key];

/** A complete language. */
export type Messages = { [K in Key]: K extends PluralKey ? PluralForms : string };

type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;
type Checked<T> = {
  [K in keyof T]: K extends Key
    ? Same<VariablesOf<T[K]>, Variables<K>> extends true
      ? T[K]
      : { "expected variables": Variables<K>; received: VariablesOf<T[K]> }
    : "unknown key";
};

/** Rejects at compile time a missing or unknown key, and a missing or invented variable. */
export const language = <const T extends Messages>(messages: T & Checked<T>): Messages => messages;
