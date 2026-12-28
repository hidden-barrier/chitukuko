FROM rust:1-slim-bookworm AS build
RUN rustup target add wasm32-unknown-unknown && cargo install trunk --locked
WORKDIR /app
COPY . .
RUN cd frontend && trunk build --release
RUN cargo build --release -p malawi-data

FROM debian:bookworm-slim
WORKDIR /app
COPY --from=build /app/target/release/malawi-data /usr/local/bin/chitukuko
# The server looks for the frontend at this path.
COPY --from=build /app/frontend/dist /app/frontend/dist
ENV HOST=0.0.0.0 PORT=8080 MALAWI_DATA_DIR=/data
VOLUME /data
EXPOSE 8080
CMD ["chitukuko"]
