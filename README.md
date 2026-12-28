# Chitukuko

Development indices for Malawi: national indicators, district figures and CDF project tracking in one web app.

*Chitukuko* means "development" in Chichewa.

**Live:** <https://chitukuko.onrender.com/> (free hosting, so the first visit after a quiet spell takes a while)

## Features

- **National indicators:** World Bank time series with CSV export.
- **Districts:** population, CDF allocation and project counts for all 36 councils, with a map.
- **Projects:**
  - A personal tracker for council and CDF projects.
  - Live projects from the CDF dashboard, each with its own shareable page.
  - Flags for figures worth checking, such as money spent with 0% progress.
  - Change history, recorded from the first download onwards.
  - PPDA tenders, award notices and intentions to award.
- **Sources:** where each figure comes from.

## Stack

Rust throughout: [Axum](https://github.com/tokio-rs/axum) on the backend and [Leptos](https://leptos.dev) (compiled to WebAssembly) on the frontend.

## Running it

You need a recent stable Rust (1.88 or later) and [Trunk](https://trunkrs.dev).

```bash
rustup target add wasm32-unknown-unknown
cargo install trunk --locked

(cd frontend && trunk build --release)
cargo run --release
```

Then open <http://127.0.0.1:8080>. The backend serves the built frontend, so rebuild with Trunk after frontend changes.

| Variable | Default | Purpose |
|---|---|---|
| `PORT` | `8080` | Port to listen on |
| `HOST` | `127.0.0.1` | Address to listen on. Use `0.0.0.0` to accept outside connections |
| `ADMIN_TOKEN` | not set | Admin key needed to add, edit or delete tracker entries |
| `MALAWI_DATA_DIR` | `./data` in the project folder | Where tracker entries and change history are saved |

Back up the data folder. It is not in git.

Run the tests with `cargo test -p malawi-data`.

## Data sources

| Data | Source | How it is loaded |
|---|---|---|
| National indicators | [World Bank Open Data](https://data.worldbank.org/country/malawi) | Live, cached 1 hour |
| CDF projects | [CDF dashboard](https://cdf.local.gov.mw/projects) | Live, cached 1 hour |
| Procurement notices | [PPDA](https://ppda.mw/) | Live, cached 1 hour |
| District population (2023 projection) | [HDX COD-PS](https://data.humdata.org/dataset/cod-ps-mwi) | Live, cached 1 hour |
| CDF allocations | 2026/27 Approved Financial Statement, Annex 5 ([Ministry of Finance](https://finance.gov.mw/)) | Built in |
| District boundaries | HDX COD-AB 2023 | Built in |

Each source keeps its own terms of use; check them before reusing the data. The CDF dashboard and PPDA are read from the public websites, so a change to either site can break loading.

This is an independent project, not a government service. Figures can differ from official records, and a flag means a figure is worth checking, not that anything is wrong.

## Deploying

The `Dockerfile` builds the frontend and backend into one image.

Set `ADMIN_TOKEN` to a long random value, for example from `openssl rand -hex 24`. If the server accepts outside connections and no token is set, the tracker is read-only. **Behind a reverse proxy on the same machine, always set the token**, because the server cannot tell that visitors are remote.

Tracker entries and change history are saved in `/data` inside the container. Mount persistent storage there, or they are lost when the container is replaced. This includes Render's free tier.

## Photo credits

Craig Manners, Abrahan Echeverria, Omar Hakeem (Unsplash) and Sinal Multimedia (Pexels).

## Licence

The code is free software under the GNU General Public License, version 3 or (at your option) any later version. See [LICENSE](LICENSE).

This does not cover the photos, which keep their own licences, or the data, which belongs to its sources.
