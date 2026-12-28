import { useState } from 'react';
import type { Dispatch, SetStateAction } from 'react';
import { api } from '../lib/api';
import { t } from '../lib/i18n';
import type { LibraryConfirmState } from '../lib/appDefaults';
import type { AppSettings, Lang, LibraryFile, LibraryListing, ToastLevel } from '../lib/types';

interface LibraryActionsDeps {
  lang: Lang;
  library: LibraryListing;
  libraryOverride: string | null;
  setLibrary: Dispatch<SetStateAction<LibraryListing>>;
  setLibraryOverride: Dispatch<SetStateAction<string | null>>;
  settingsRef: { current: AppSettings | null };
  pushToast: (level: ToastLevel, title: string, message?: string, details?: string, force?: boolean) => void;
  pushError: (l: Lang, err: unknown, titleKey?: string, level?: ToastLevel) => void;
}

export function useLibraryActions({
  lang,
  library,
  libraryOverride,
  setLibrary,
  setLibraryOverride,
  pushToast,
  pushError,
}: LibraryActionsDeps) {
  const [extracting, setExtracting] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<LibraryConfirmState>(null);

  const refreshLibrary = async () => {
    try { setLibrary(await api.libraryList()); } catch (err) { pushError(lang, err); }
  };
  const openLibraryFolder = async () => {
    try { await api.openFolderInRustyfiles(library.dir || null); } catch (err) { pushError(lang, err); }
  };
  const runLibraryFile = async (file: LibraryFile) => {
    try { await api.libraryOpen(file.filename); } catch (err) { pushError(lang, err); }
  };
  const revealLibraryFile = async (file: LibraryFile) => {
    try { await api.libraryReveal(file.filename); } catch (err) { pushError(lang, err); }
  };
  const extractLibraryFile = async (file: LibraryFile) => {
    setExtracting(file.filename);
    try {
      const path = await api.libraryExtract(file.filename);
      pushToast('success', t(lang, 'toast.libExtracted'), t(lang, 'library.extracted', { path }));
      await refreshLibrary();
    } catch (err) {
      pushError(lang, err);
    } finally {
      setExtracting(null);
    }
  };
  const resetLibraryDir = async () => {
    try {
      const listing = await api.librarySetDir(null);
      setLibrary(listing);
      setLibraryOverride(null);
    } catch (err) {
      pushError(lang, err);
    }
  };
  const confirmModal = async () => {
    if (!confirm) return;
    // Защита в глубину: массовое удаление во внешней папке запрещено даже при прямом вызове.
    if (confirm.type === 'deleteAll' && libraryOverride) {
      pushToast('warning', t(lang, 'library.deleteAll'), t(lang, 'library.deleteAllDisabledHint'));
      setConfirm(null);
      return;
    }
    try {
      if (confirm.type === 'deleteFile') {
        setLibrary(await api.libraryDelete(confirm.file.filename));
        pushToast('success', t(lang, 'toast.libDeleted'), confirm.file.filename);
      } else {
        setLibrary(await api.libraryDeleteAll());
        pushToast('success', t(lang, 'toast.libDeletedAll'));
      }
    } catch (err) {
      pushError(lang, err);
    } finally {
      setConfirm(null);
    }
  };

  return {
    extracting,
    confirm,
    setConfirm,
    refreshLibrary,
    openLibraryFolder,
    runLibraryFile,
    revealLibraryFile,
    extractLibraryFile,
    resetLibraryDir,
    confirmModal,
  };
}
