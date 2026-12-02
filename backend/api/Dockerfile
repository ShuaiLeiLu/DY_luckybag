ARG GO_IMAGE=golang:1.23-alpine
FROM ${GO_IMAGE} AS build
WORKDIR /src
COPY go.mod go.sum ./
COPY *.go ./
COPY red_bag_gift_prices.json builtin_task_templates.json legacy_task_template_defaults.json ./
RUN --mount=type=cache,target=/go/pkg/mod --mount=type=cache,target=/root/.cache/go-build CGO_ENABLED=0 go build -mod=readonly -trimpath -ldflags="-s -w" -o /out/zhisuan-api .

FROM scratch
USER 10001:10001
COPY --from=build /out/zhisuan-api /zhisuan-api
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
EXPOSE 8788
ENTRYPOINT ["/zhisuan-api"]
