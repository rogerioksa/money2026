import { useState } from "react";
import { useProfile } from "../../app/AuthGate";
import { ImportPage } from "./ImportPage";
import { CardImportPage } from "./CardImportPage";
import { NfeXmlImportPage } from "./NfeXmlImportPage";
export function ImportWorkspace() {
  const profile = useProfile();
  const isBusiness = profile.active?.kind === "business";
  const [mode, setMode] = useState("bank");
  return (
    <>
      <div
        className="view-switcher"
        role="group"
        aria-label="Destino da importação"
      >
        <button
          className="action"
          aria-pressed={mode === "bank"}
          onClick={() => setMode("bank")}
        >
          Extrato de conta
        </button>
        <button
          className="action"
          aria-pressed={mode === "card"}
          onClick={() => setMode("card")}
        >
          Compras no cartão
        </button>
        {isBusiness && (
          <button
            className="action"
            aria-pressed={mode === "nfe"}
            onClick={() => setMode("nfe")}
          >
            XML de NF-e
          </button>
        )}
      </div>
      <p>Trocar o destino descarta a prévia ainda não confirmada.</p>
      {mode === "bank" ? (
        <ImportPage />
      ) : mode === "card" ? (
        <CardImportPage />
      ) : (
        <NfeXmlImportPage />
      )}
    </>
  );
}
