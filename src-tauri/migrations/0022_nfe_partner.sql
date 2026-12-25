-- 0022_nfe_partner.sql: vincula a NF-e ao cliente/fornecedor (emitente no XML ou selecionado
-- manualmente). A chave de acesso já é armazenada em erp_nfe.access_key.
ALTER TABLE erp_nfe ADD COLUMN partner_id INTEGER REFERENCES erp_partners(id) ON DELETE SET NULL;

CREATE INDEX idx_erp_nfe_partner ON erp_nfe(profile_id, partner_id);
CREATE INDEX idx_erp_nfe_access_key ON erp_nfe(profile_id, access_key);
