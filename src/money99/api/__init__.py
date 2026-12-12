"""Registro dos blueprints Flask."""

from __future__ import annotations

from flask import Flask


def register_blueprints(app: Flask) -> None:
    from money99.api import (
        accounts_bp,
        alerts_bp,
        auth_bp,
        budgets_bp,
        card_bp,
        catalog_bp,
        categories_bp,
        cnpj_bp,
        cost_centers_bp,
        debt_bp,
        favorecidos_bp,
        import_bp,
        investments_bp,
        invoices_bp,
        lifetime_bp,
        maintenance_bp,
        mei_bp,
        platform_bp,
        profiles_bp,
        purpose_bp,
        reconcile_bp,
        reports_bp,
        schedules_bp,
        tax_bp,
        time_entries_bp,
        titles_bp,
        transactions_bp,
    )

    app.register_blueprint(auth_bp.bp)
    app.register_blueprint(profiles_bp.bp)
    app.register_blueprint(cnpj_bp.bp)
    app.register_blueprint(accounts_bp.bp)
    app.register_blueprint(categories_bp.bp)
    app.register_blueprint(transactions_bp.bp)
    app.register_blueprint(titles_bp.bp)
    app.register_blueprint(cost_centers_bp.bp)
    app.register_blueprint(budgets_bp.bp)
    app.register_blueprint(reports_bp.bp)
    app.register_blueprint(purpose_bp.bp)
    app.register_blueprint(reconcile_bp.bp)
    app.register_blueprint(import_bp.bp)
    app.register_blueprint(mei_bp.bp)
    app.register_blueprint(maintenance_bp.bp)
    app.register_blueprint(favorecidos_bp.bp)
    app.register_blueprint(catalog_bp.bp)
    app.register_blueprint(invoices_bp.bp)
    app.register_blueprint(time_entries_bp.bp)
    app.register_blueprint(card_bp.bp)
    app.register_blueprint(debt_bp.bp)
    app.register_blueprint(investments_bp.bp)
    app.register_blueprint(schedules_bp.bp)
    app.register_blueprint(alerts_bp.bp)
    app.register_blueprint(lifetime_bp.bp)
    app.register_blueprint(tax_bp.bp)
    app.register_blueprint(platform_bp.bp)
