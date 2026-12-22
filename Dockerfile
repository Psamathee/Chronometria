FROM --platform=$BUILDPLATFORM golang:1.26-alpine AS build
WORKDIR /src
COPY Server/ ./
ARG TARGETARCH
RUN CGO_ENABLED=0 GOOS=linux GOARCH=$TARGETARCH GOPROXY=off go build -trimpath -ldflags="-s -w" -o /chronometria .
FROM scratch
COPY --from=build /chronometria /chronometria
USER 1000:10
EXPOSE 18767
ENTRYPOINT ["/chronometria"]
CMD ["-libraries","-root","/libraries","-state","/data"]
