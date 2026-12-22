export type Guard = (work: () => Promise<unknown>) => void;

export function problemText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export function useGuard(setProblem: (text: string) => void): Guard {
  return (work) => {
    setProblem("");
    work().catch((error) => setProblem(problemText(error)));
  };
}
