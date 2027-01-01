import { createContext, useContext } from "react";

export type Doing = {
  /** Do something that can fail. Says `done` when it worked, with a way back; `after` comes in both cases. */
  run: (what: Promise<unknown>, done?: string, after?: () => void) => void;
  copy: (text: string) => void;
};

export const DoContext = createContext<Doing>({ run: () => undefined, copy: () => undefined });
export const useDo = () => useContext(DoContext);
