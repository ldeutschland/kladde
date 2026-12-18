export type Guard = (work: () => Promise<unknown>) => void;

export function useGuard(setProblem: (text: string) => void): Guard {
  return (work) => {
    setProblem("");
    work().catch((error) => setProblem(String(error)));
  };
}
