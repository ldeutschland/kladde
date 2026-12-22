const adding = new Set<string>();

export async function whileAdding<Result>(
  id: string,
  add: () => Promise<Result>,
) {
  adding.add(id);

  try {
    return await add();
  } finally {
    adding.delete(id);
  }
}

export function isAddedHere(id: string) {
  return adding.has(id);
}
