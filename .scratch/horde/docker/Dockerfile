FROM leaf-backend:latest
USER root
RUN apt-get update && apt-get install -y --no-install-recommends git patch && rm -rf /var/lib/apt/lists/*
USER dev
