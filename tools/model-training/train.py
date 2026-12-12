"""
ValueOS 社区版3维模型训练脚本

模型结构:
  输入: 32维特征向量
  编码层: Linear(32, 64) + ReLU → Linear(64, 32) + ReLU
  输出: 3个并行头 (value, importance, emotion), 每个 Linear(32, 1) + Sigmoid
  参数量: ~5,000

用法:
  python train.py                          # 训练并导出
  python train.py --epochs 200             # 自定义训练轮数
  python train.py --output models/         # 指定输出目录
"""

import argparse
import json
import os
import time

import numpy as np
import torch
import torch.nn as nn
from torch.utils.data import DataLoader, TensorDataset


class CommunityValueModel(nn.Module):
    """社区版3维价值评估模型"""

    def __init__(self):
        super().__init__()
        self.encoder = nn.Sequential(
            nn.Linear(32, 64),
            nn.ReLU(),
            nn.Linear(64, 32),
            nn.ReLU(),
        )
        self.value_head = nn.Sequential(nn.Linear(32, 1), nn.Sigmoid())
        self.importance_head = nn.Sequential(nn.Linear(32, 1), nn.Sigmoid())
        self.emotion_head = nn.Sequential(nn.Linear(32, 1), nn.Sigmoid())

    def forward(self, x):
        h = self.encoder(x)
        return self.value_head(h), self.importance_head(h), self.emotion_head(h)


def generate_synthetic_data(n_samples: int = 10000, seed: int = 42):
    """
    生成合成训练数据

    特征分布模拟真实任务场景:
      - 前3维: CPU/内存/IO使用率 (连续值)
      - 第4维: 运行时间 (归一化)
      - 第5维: 用户ID (归一化)
      - 其余: 填充特征

    标签规则:
      - value: 高CPU低IO的任务更有价值
      - importance: 系统/交互任务更重要
      - emotion: 高IO高CPU的任务更紧急
    """
    rng = np.random.RandomState(seed)

    # 生成特征
    features = rng.rand(n_samples, 32).astype(np.float32)

    # 基于特征计算标签 (模拟专家规则)
    cpu = features[:, 0]
    mem = features[:, 1]
    io_wait = features[:, 2]

    # 价值: 高CPU利用 + 低IO等待 → 高价值
    value = (0.4 * cpu + 0.3 * (1 - io_wait) + 0.2 * mem + 0.1 * rng.rand(n_samples))
    value = np.clip(value, 0, 1).astype(np.float32)

    # 重要性: 系统进程特征(低user_id) + 高CPU → 高重要性
    importance = (0.35 * (1 - features[:, 4]) + 0.35 * cpu + 0.2 * mem + 0.1 * rng.rand(n_samples))
    importance = np.clip(importance, 0, 1).astype(np.float32)

    # 情感/紧急度: 高IO + 高CPU → 高紧急度
    emotion = (0.5 * io_wait + 0.3 * cpu + 0.1 * mem + 0.1 * rng.rand(n_samples))
    emotion = np.clip(emotion, 0, 1).astype(np.float32)

    return features, value, importance, emotion


def train_model(model, dataloader, epochs: int, lr: float = 1e-3):
    """训练模型"""
    optimizer = torch.optim.Adam(model.parameters(), lr=lr)
    criterion = nn.MSELoss()

    model.train()
    for epoch in range(epochs):
        total_loss = 0.0
        for batch_x, batch_v, batch_i, batch_e in dataloader:
            pred_v, pred_i, pred_e = model(batch_x)

            loss = (
                criterion(pred_v.squeeze(), batch_v)
                + criterion(pred_i.squeeze(), batch_i)
                + criterion(pred_e.squeeze(), batch_e)
            )

            optimizer.zero_grad()
            loss.backward()
            optimizer.step()
            total_loss += loss.item()

        if (epoch + 1) % 20 == 0:
            avg = total_loss / len(dataloader)
            print(f"  Epoch {epoch+1}/{epochs}  loss={avg:.6f}")

    return model


def export_onnx(model, output_path: str):
    """导出ONNX模型"""
    model.eval()
    dummy = torch.randn(1, 32)
    torch.onnx.export(
        model,
        dummy,
        output_path,
        input_names=["features"],
        output_names=["value", "importance", "emotion"],
        dynamic_axes={"features": {0: "batch"}},
        opset_version=17,
        dynamo=False,
    )
    size_kb = os.path.getsize(output_path) / 1024
    print(f"  ONNX model saved: {output_path} ({size_kb:.1f} KB)")


def quantize_int8(onnx_path: str, output_path: str):
    """INT8动态量化"""
    from onnxruntime.quantization import QuantType, quantize_dynamic

    quantize_dynamic(
        onnx_path,
        output_path,
        weight_type=QuantType.QUInt8,
    )
    size_kb = os.path.getsize(output_path) / 1024
    print(f"  INT8 model saved: {output_path} ({size_kb:.1f} KB)")


def benchmark_inference(onnx_path: str, n_runs: int = 1000):
    """基准测试推理延迟"""
    import onnxruntime as ort

    sess = ort.InferenceSession(onnx_path)
    dummy = np.random.randn(1, 32).astype(np.float32)

    # warmup
    for _ in range(10):
        sess.run(None, {"features": dummy})

    # benchmark
    latencies = []
    for _ in range(n_runs):
        t0 = time.perf_counter()
        sess.run(None, {"features": dummy})
        latencies.append((time.perf_counter() - t0) * 1000)

    avg = np.mean(latencies)
    p50 = np.percentile(latencies, 50)
    p99 = np.percentile(latencies, 99)
    print(f"  Inference benchmark ({n_runs} runs):")
    print(f"    avg={avg:.3f}ms  p50={p50:.3f}ms  p99={p99:.3f}ms")
    return avg


def count_parameters(model):
    return sum(p.numel() for p in model.parameters())


def main():
    parser = argparse.ArgumentParser(description="ValueOS community model training")
    parser.add_argument("--output", default="models", help="Output directory")
    parser.add_argument("--epochs", type=int, default=100, help="Training epochs")
    parser.add_argument("--batch-size", type=int, default=256, help="Batch size")
    parser.add_argument("--lr", type=float, default=1e-3, help="Learning rate")
    parser.add_argument("--samples", type=int, default=10000, help="Synthetic samples")
    parser.add_argument("--skip-quantize", action="store_true", help="Skip INT8 quantization")
    parser.add_argument("--skip-benchmark", action="store_true", help="Skip inference benchmark")
    args = parser.parse_args()

    os.makedirs(args.output, exist_ok=True)

    # 1. 生成数据
    print("[1/5] Generating synthetic training data...")
    features, v_labels, i_labels, e_labels = generate_synthetic_data(args.samples)
    print(f"  Samples: {args.samples}, Feature dim: {features.shape[1]}")

    dataset = TensorDataset(
        torch.from_numpy(features),
        torch.from_numpy(v_labels),
        torch.from_numpy(i_labels),
        torch.from_numpy(e_labels),
    )
    dataloader = DataLoader(dataset, batch_size=args.batch_size, shuffle=True)

    # 2. 训练
    print(f"[2/5] Training model (epochs={args.epochs})...")
    model = CommunityValueModel()
    print(f"  Parameters: {count_parameters(model):,}")
    model = train_model(model, dataloader, epochs=args.epochs, lr=args.lr)

    # 3. 导出ONNX
    print("[3/5] Exporting ONNX model...")
    onnx_path = os.path.join(args.output, "community-3d-v1.onnx")
    export_onnx(model, onnx_path)

    # 4. INT8量化
    if not args.skip_quantize:
        print("[4/5] Quantizing to INT8...")
        int8_path = os.path.join(args.output, "community-3d-v1-int8.onnx")
        quantize_int8(onnx_path, int8_path)
    else:
        print("[4/5] Skipping INT8 quantization")

    # 5. 基准测试
    if not args.skip_benchmark:
        print("[5/5] Benchmarking inference latency...")
        avg_ms = benchmark_inference(onnx_path)
        if avg_ms < 2.0:
            print(f"  PASS: avg latency {avg_ms:.3f}ms < 2ms target")
        else:
            print(f"  WARN: avg latency {avg_ms:.3f}ms exceeds 2ms target")
    else:
        print("[5/5] Skipping benchmark")

    # 保存元数据
    meta = {
        "name": "community-3d-v1",
        "version": "0.1.0",
        "dimensions": ["value", "importance", "emotion"],
        "input_dim": 32,
        "parameters": count_parameters(model),
        "framework": "pytorch",
        "onnx_path": onnx_path,
    }
    meta_path = os.path.join(args.output, "community-3d-v1.json")
    with open(meta_path, "w") as f:
        json.dump(meta, f, indent=2)
    print(f"  Metadata saved: {meta_path}")

    print("\nDone! Models ready for integration.")


if __name__ == "__main__":
    main()
