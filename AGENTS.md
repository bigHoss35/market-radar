# Market Radar agent instructions
- The owner prefers no manual coding; ship complete, tested changes and minimal launch steps.
- Keep real-money trading entirely absent unless separately requested and reviewed. This project uses Alpaca paper only. No credentials in source, logs, SQLite or chat.
- Separate actual observations from derived claims; timestamp source publication, receipt and computation. Preserve evidence and source links. Demo data is fictional and must be labeled.
- Do not present research priority as prediction, confidence of profit, or a recommendation. No automated execution until a prospective paper-trading evaluation, explicit rules and user approval.
- Keep thresholds and caps explicit, review them before promoting rules, and use no margin, shorting, options or live orders.
- Use standard library for now, SQLite, Python 3.10+. Run `python3 -m unittest discover -s tests -v` from repo root for validation.
