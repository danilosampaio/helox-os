// Every text the shell and its own apps show. The two languages have the same shape, which the type checker enforces.
const pt = {
  launcher: "Aplicativos",
  minimize: "Minimizar",
  maximize: "Maximizar",
  restore: "Restaurar",
  close: "Fechar",
  resize: "Redimensionar",
  apps: { about: "Sobre", notes: "Notas", probe: "Desempenho", files: "Arquivos", terminal: "Terminal" },
  files: {
    up: "Pasta acima",
    reload: "Atualizar",
    newFolder: "Nova pasta",
    folderName: "Nome da pasta",
    create: "Criar",
    cancel: "Cancelar",
    remove: "Excluir",
    confirmRemove: (name: string) => `Excluir "${name}"?`,
    empty: "Pasta vazia.",
    truncated: "Só o começo do arquivo é mostrado.",
    name: "Nome",
    size: "Tamanho",
    modified: "Modificado",
  },
  terminal: { ended: "Sessão encerrada." },
  session: {
    menu: "Sessão",
    logout: "Sair",
    reboot: "Reiniciar",
    shutdown: "Desligar",
    confirm: (what: string) => `Confirmar: ${what.toLowerCase()}`,
  },
  login: {
    title: "Entrar",
    user: "Usuário",
    password: "Senha",
    enter: "Entrar",
    checking: "Verificando…",
    entering: "Entrando…",
    wrong: "Usuário ou senha incorretos.",
  },
  errors: {
    unavailable: "Sem ligação com o sistema.",
    denied: "Sem permissão.",
    not_found: "Não encontrado.",
    exists: "Já existe algo com esse nome.",
    not_empty: "A pasta não está vazia.",
    failed: "Não deu certo.",
  },
};

const en: typeof pt = {
  launcher: "Applications",
  minimize: "Minimize",
  maximize: "Maximize",
  restore: "Restore",
  close: "Close",
  resize: "Resize",
  apps: { about: "About", notes: "Notes", probe: "Performance", files: "Files", terminal: "Terminal" },
  files: {
    up: "Parent folder",
    reload: "Reload",
    newFolder: "New folder",
    folderName: "Folder name",
    create: "Create",
    cancel: "Cancel",
    remove: "Delete",
    confirmRemove: (name) => `Delete "${name}"?`,
    empty: "Empty folder.",
    truncated: "Only the beginning of the file is shown.",
    name: "Name",
    size: "Size",
    modified: "Modified",
  },
  terminal: { ended: "Session ended." },
  session: {
    menu: "Session",
    logout: "Sign out",
    reboot: "Restart",
    shutdown: "Shut down",
    confirm: (what) => `Confirm: ${what.toLowerCase()}`,
  },
  login: {
    title: "Sign in",
    user: "User",
    password: "Password",
    enter: "Sign in",
    checking: "Checking…",
    entering: "Signing in…",
    wrong: "Wrong user or password.",
  },
  errors: {
    unavailable: "No link to the system.",
    denied: "Not allowed.",
    not_found: "Not found.",
    exists: "Something with that name already exists.",
    not_empty: "The folder is not empty.",
    failed: "It didn't work.",
  },
};

export const language = navigator.language.toLowerCase().startsWith("pt") ? "pt" : "en";
export const locale = language === "pt" ? "pt-BR" : "en-US";
export const t = language === "pt" ? pt : en;

/** The text for an error of the system, by its code. */
export function errorText(error: unknown): string {
  const code = (error as { code?: string } | null)?.code ?? "failed";
  return code in t.errors ? t.errors[code as keyof typeof t.errors] : t.errors.failed;
}
